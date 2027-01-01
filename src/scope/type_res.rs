use crate::compiler::VkslCompiler;
use crate::parser::ast::{BuiltinType, PrimitivePrimitiveType, PrimitiveType};
use crate::parser::err::{ParseErr, ParseErrType};
use crate::scope::ast::Ast;
use crate::scope::ast::expr::{BinExpr, BlockExpr, BuiltinFnCallExpr, Expr, UnaryExpr, VarFlavour};
use crate::scope::ast::stmt::{ExprStmt, MethodDeclStmt, Stmt};
use crate::scope::ast::tokens::ITokenHolder;
use crate::scope::ast::ty::{ArrayType, StructRef, TupleDef, Type};
use crate::scope::builtins::BuiltinFn;
use crate::scope::{SharedScope, SwizzlePart, SymbolId, SymbolSpecies};
use crate::token::{Operator, TokCtx};
use crate::{parser, symbol};
use itertools::{Either, Itertools};
use mvutils::utils::TetrahedronOp;
use std::collections::HashSet;
use std::hint::unreachable_unchecked;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ExprFlavour {
    Lit,
    Const,
    Temp,
    Var,
    Uniform,
}

impl ExprFlavour {
    pub fn merge(self, other: ExprFlavour) -> Self {
        match (self, other) {
            (ExprFlavour::Const, _) | (_, ExprFlavour::Const) => ExprFlavour::Const,
            // i am NOT handling (a > b ? arr1 : arr2)[10] = value;
            // (ExprFlavour::Var, ExprFlavour::Var) => ExprFlavour::Var,
            (ExprFlavour::Lit, ExprFlavour::Lit) => ExprFlavour::Lit,
            _ => ExprFlavour::Temp,
        }
    }
}

// I'm not an interface, but I Resolve Types!
pub struct ITypeResolver<'compiler> {
    compiler: &'compiler mut VkslCompiler,
    pub allow_doubles: bool,

    janitor: IInitJanitor,

    expected_returns: Vec<Type>,
    returned: bool,
    yieldable: bool,
    yielded: bool,
    yield_ty: Option<Type>,
    this_allowed: bool,
    this_types: Vec<SymbolId>,
    in_loop: bool,
    loop_interrputed: bool,

    cache_inits: bool,
    inits: Vec<Vec<SymbolId>>,
}

macro_rules! check_double {
    ($self:expr, $ty:ident, $tkn:expr) => {{
        if let Type::Primitive(p) = &$ty {
            if p.ty.primitive_ty() == PrimitivePrimitiveType::F64 && !$self.allow_doubles {
                return Err(ParseErr {
                    ty: ParseErrType::DoublesDisabled,
                    ctx: $tkn,
                    hint: Some("Consider either allowing long floats via the compiler feature or not using them".to_string())
                })
            }
        }
    }}
}

macro_rules! matches_prim {
    (
        $e:expr,
        ($($t:ident),*)
    ) => {
        match $e {
            $(
                PrimitiveType::$t => true,
            )*
            _ => false,
        }
    };
}

macro_rules! check_primitives {
    (
        $ty:ident,
        $ctx:expr,
        $hint:literal,
        ($($t:ident),*)
    ) => {{
        if let Type::Primitive(pr) = &$ty {
            if matches_prim!(pr.ty, ($($t),*)) {
                return Ok(($ty, ExprFlavour::Temp))
            }
        }

        Err(ParseErr {
            ty: ParseErrType::InvalidUnaryOperatorType($ty),
            ctx: $ctx,
            hint: Some($hint.to_string()),
        })
    }}
}

pub struct IInitJanitor {
    scope: Option<SharedScope>,
}

impl IInitJanitor {
    pub fn new() -> Self {
        IInitJanitor { scope: None }
    }

    pub fn clean_inits(&self, inits: &[SymbolId]) {
        let scope = self
            .scope
            .as_ref()
            .expect("Janitor was fired or didnt show up to work!");
        for init in inits {
            symbol!((scope => *init) try as mut Variable, sym => {
               sym.initialized = false;
            });
        }
    }

    pub fn clean_unique_inits(
        &self,
        branch_a: Vec<SymbolId>,
        mut branch_b: Vec<SymbolId>,
    ) -> Vec<SymbolId> {
        branch_b.sort();
        let mut inits = Vec::with_capacity(branch_a.len());
        let mut real_inits = Vec::with_capacity(branch_a.len());
        for init in branch_a {
            if let Ok(idx) = branch_b.binary_search(&init) {
                branch_b.remove(idx);
                real_inits.push(init);
            } else {
                inits.push(init);
            }
        }
        inits.append(&mut branch_b);
        self.clean_inits(&inits);
        real_inits
    }
}

// TODO: function `out` params, we need to change variable logic and probably add an extra type of ExprFlavour. anyways thats for later!
impl<'compiler> ITypeResolver<'compiler> {
    pub fn new(compiler: &'compiler mut VkslCompiler) -> Self {
        ITypeResolver {
            allow_doubles: compiler.options.features.double.state(false),
            compiler,
            
            janitor: IInitJanitor::new(),

            expected_returns: vec![],
            returned: false,
            yieldable: false,
            yielded: false,
            yield_ty: None,
            this_allowed: false,
            this_types: vec![],
            in_loop: false,
            loop_interrputed: false,

            cache_inits: false,
            inits: vec![],
        }
    }

    fn push_branch(&mut self) -> bool {
        let prev = self.cache_inits;
        self.cache_inits = true;
        self.inits.push(Vec::new());
        prev
    }

    fn pop_branch(&mut self, prev: bool) -> Vec<SymbolId> {
        self.cache_inits = prev;
        self.inits.pop().unwrap()
    }

    pub fn resolve_types(&mut self, ast: &mut Ast, scope: &SharedScope) -> parser::Result<()> {
        self.janitor.scope = Some(scope.clone());
        // TODO: figure out whether function recusion check happens after simple always on optimizations? (maybe we dont have them in which case we build the static call graph here)
        for stmt in ast {
            self.handle_stmt(stmt, scope)?;
        }
        Ok(())
    }

    fn handle_stmt(&mut self, stmt: &mut Stmt, scope: &SharedScope) -> parser::Result<()> {
        macro_rules! opt_stmt {
            ($path:expr, $code:block else $code2:block) => {
                if let Some(stmt) = &mut $path {
                    self.handle_stmt(stmt, scope)?;
                    $code
                } else $code2
            };
            ($path:expr, $code:block) => {
                if let Some(stmt) = &mut $path {
                    self.handle_stmt(stmt, scope)?;
                    $code
                }
            };
            ($path:expr) => {
                if let Some(stmt) = &mut $path {
                    self.handle_stmt(stmt, scope)?;
                }
            };
        }

        macro_rules! opt_expr {
            ($path:expr, $scope:expr; $name:ident => $code:block) => {
                if let Some(expr) = &mut $path {
                    let $name = self.handle_expr(expr, $scope)?.0;
                    $code
                }
            };
            ($path:expr, $scope:expr) => {
                if let Some(expr) = &mut $path {
                    self.handle_expr(expr, $scope)?;
                }
            };
            ($path:expr; $name:ident => $code:block) => {
                if let Some(expr) = &mut $path {
                    let $name = self.handle_expr(expr, scope)?.0;
                    $code
                }
            };
            ($path:expr) => {
                if let Some(expr) = &mut $path {
                    self.handle_expr(expr, scope)?;
                }
            };
        }

        macro_rules! ensure_cond_strict {
            ($ty:ident, $ctx:expr) => {
                if matches!($ty, Type::Never) || $ty != PrimitiveType::Bool.into() {
                    return Err(ParseErr {
                        ty: ParseErrType::IllegalConditionType($ty),
                        ctx: $ctx,
                        hint: Some("conditions must always resolve to a boolean".to_string()),
                    });
                }
            };
        }

        macro_rules! ensure_cond {
            ($ty:ident, $ctx:expr, $expr:expr, $tok:expr) => {
                if matches!($ty, Type::Never) {
                    *stmt = Stmt::Expr(ExprStmt {
                        expr: $expr,
                        semi_tkn: $tok,
                    });
                    return Ok(());
                }
                if matches!($ty, Type::Never) || $ty != PrimitiveType::Bool.into() {
                    return Err(ParseErr {
                        ty: ParseErrType::IllegalConditionType($ty),
                        ctx: $ctx,
                        hint: Some("conditions must always resolve to a boolean".to_string()),
                    });
                }
            };
        }

        // TODO: implicit number casts need implementing for yield and return + variable assignment
        match stmt {
            Stmt::Return(r) => {
                if self.expected_returns.is_empty() {
                    return Err(ParseErr {
                        ty: ParseErrType::ReturnNotAllowed,
                        ctx: r.return_tkn.clone(),
                        hint: Some("returns can only be used inside functions".to_string()),
                    });
                }

                let expected = self.expected_returns.last().unwrap().clone();

                if let Some(expr) = &mut r.expr {
                    if expected == Type::Void {
                        return Err(ParseErr {
                            ty: ParseErrType::ReturnValueNotAllowed,
                            ctx: expr.merge_and_full(),
                            hint: None,
                        });
                    }

                    let ty = self.handle_expr(expr, scope)?.0;

                    if ty != expected {
                        return Err(ParseErr {
                            ty: ParseErrType::MismatchedReturnTypes(expected, ty),
                            ctx: expr.merge_and_full(),
                            hint: None,
                        });
                    }
                } else {
                    if expected != Type::Void {
                        return Err(ParseErr {
                            ty: ParseErrType::ReturnValueRequired,
                            ctx: r.return_tkn.clone(),
                            hint: None,
                        });
                    }
                }

                self.returned = true;
            }

            Stmt::Yield(y) => {
                if !self.yieldable {
                    return Err(ParseErr {
                        ty: ParseErrType::YieldNotAllowed,
                        ctx: y.yield_tkn.clone(),
                        hint: Some("yields can only be used inside expression blocks".to_string()),
                    });
                }

                let ty = self.handle_expr(&mut y.expr, scope)?.0;

                if matches!(ty, Type::Never) {
                    *stmt = Stmt::Expr(ExprStmt {
                        expr: y.expr.clone(),
                        semi_tkn: y.semi_tkn.clone(),
                    });
                    return Ok(());
                }

                if let Some(previous_yield) = &self.yield_ty {
                    if &ty != previous_yield {
                        return Err(ParseErr {
                            ty: ParseErrType::MismatchedYieldTypes(previous_yield.clone(), ty),
                            ctx: y.yield_tkn.clone(),
                            hint: None,
                        });
                    }
                } else {
                    self.yield_ty = Some(ty);
                }

                self.yielded = true;
            }

            Stmt::If(i) => {
                let ty = self.handle_expr(&mut i.cond, scope)?.0;

                ensure_cond!(
                    ty,
                    TokCtx::merge(i.l_paren.clone(), i.r_paren.clone()),
                    i.cond.clone(),
                    i.r_paren.clone()
                );

                debug_assert!(!self.yielded); // i cannot imagine this being false
                debug_assert!(!self.returned);
                debug_assert!(!self.loop_interrputed);

                let prev = self.push_branch();

                self.handle_stmt(&mut i.branch, scope)?;

                // unless the retard known as myself fucks this up later these should never be both true
                debug_assert!(!self.returned || !self.yielded);
                let true_yielded = self.yielded;
                let true_returned = self.returned;
                let true_loopi = self.loop_interrputed;
                self.yielded = false;
                self.returned = false;
                self.loop_interrputed = false;

                let a = self.pop_branch(prev);
                self.janitor.clean_inits(&a);
                let prev = self.push_branch();

                opt_stmt!(i.else_branch, {
                    debug_assert!(!self.returned || !self.yielded);
                    self.yielded = (true_yielded || true_returned) && (self.yielded || self.returned) && (self.yielded || true_yielded);
                    self.loop_interrputed = (true_loopi || true_returned) && (self.loop_interrputed || self.returned) && (self.loop_interrputed || true_loopi);
                    self.returned &= true_returned;

                    let b = self.pop_branch(prev);
                    let mut keep = self.janitor.clean_unique_inits(a, b);
                    if self.cache_inits {
                        self.inits.last_mut().unwrap().append(&mut keep);
                    }
                } else {
                    self.pop_branch(prev);
                });
            }
            Stmt::For(f) => {
                opt_expr!(f.start_cond, &f.scope; ty => {
                    if matches!(ty, Type::Never) {
                        *stmt = Stmt::Expr(ExprStmt {
                            expr: f.start_cond.take().unwrap(),
                            semi_tkn: f.semi1_tkn.clone(),
                        });
                        return Ok(());
                    }
                });

                opt_expr!(f.cond, &f.scope; ty => {
                    ensure_cond!(ty, TokCtx::merge(f.semi1_tkn.clone(), f.semi2_tkn.clone()), f.cond.take().unwrap(), f.semi2_tkn.clone());
                });

                debug_assert!(!self.yielded);
                debug_assert!(!self.returned);
                debug_assert!(!self.loop_interrputed);

                let prev = self.push_branch();
                opt_expr!(f.after_run, &f.scope);
                let inits = self.pop_branch(prev);
                self.janitor.clean_inits(&inits);

                self.yielded = false;
                self.returned = false;
                self.loop_interrputed = false;

                let prev_loop = self.in_loop;
                self.in_loop = true;

                let prev = self.push_branch();
                self.handle_stmt(&mut f.block, &f.scope)?;
                debug_assert!(!self.returned || !self.yielded);

                let mut inits = self.pop_branch(prev);

                if f.cond.is_some() {
                    self.returned = false;
                    self.yielded = false;
                    self.janitor.clean_inits(&inits);
                } else if self.cache_inits {
                    self.inits.last_mut().unwrap().append(&mut inits);
                }

                self.loop_interrputed = false;
                self.in_loop = prev_loop;
            }
            Stmt::While(w) => {
                let ty = self.handle_expr(&mut w.cond, scope)?.0;

                ensure_cond!(
                    ty,
                    TokCtx::merge(w.l_paren.clone(), w.r_paren.clone()),
                    w.cond.clone(),
                    w.r_paren.clone()
                );

                debug_assert!(!self.yielded);
                debug_assert!(!self.returned);
                debug_assert!(!self.loop_interrputed);

                let prev_loop = self.in_loop;
                self.in_loop = true;

                let prev = self.push_branch();
                self.handle_stmt(&mut w.block, scope)?;
                debug_assert!(!self.returned || !self.yielded);

                let inits = self.pop_branch(prev);
                self.janitor.clean_inits(&inits);

                // idk i dont think we can guarantee at least 1 run of the loop as of this level of ast
                self.returned = false;
                self.yielded = false;

                self.loop_interrputed = false;
                self.in_loop = prev_loop;
            }
            Stmt::MethodDecl(s) => {
                let prev_this = self.this_allowed;
                let prev_init = self.cache_inits;
                self.this_allowed = false;
                self.cache_inits = false;
                self.handle_method_decl(s, scope)?;
                self.this_allowed = prev_this;
                self.cache_inits = prev_init;
            }
            Stmt::VarDecl(v) => {
                symbol!((scope => v.symbol) as mut Variable, sym => {
                    opt_expr!(sym.init; ty => {
                        sym.initialized = true;
                        if matches!(ty, Type::Never) {
                            *stmt = Stmt::Expr(ExprStmt {
                                expr: sym.init.take().unwrap(),
                                semi_tkn: sym.semi_tkn.clone(),
                            });
                            // ok like we should NEVER access this but im paranoid
                            sym.ty = Some(Type::Never);
                            return Ok(());
                        } else if let Some(expected) = sym.ty.as_ref() {
                            let ty = ty.try_cast_no_err(expected.clone());
                            check_double!(self, ty, sym.init.as_ref().unwrap().merge_and_full());
                            
                            if &ty != expected && !matches!(ty, Type::Unknown) {
                                return Err(ParseErr {
                                    ty: ParseErrType::MismatchedTypes(sym.name.val.clone(), expected.clone(), ty.clone()),
                                    ctx: sym.eq_tkn.clone().unwrap(),
                                    hint: Some(format!("consider changing type of the variable: `let {}: {} {}`", sym.name.val, ty, TokCtx::merge(sym.eq_tkn.clone().unwrap(), sym.semi_tkn.clone()))),
                                });
                            }
                        } else {
                            if matches!(ty, Type::Unknown) {
                                return Err(ParseErr {
                                    ty: ParseErrType::TypeAnnotationsNeeded,
                                    ctx: sym.name.tkn.clone(),
                                    hint: Some("Functions called using the `force_unsupported_functions` feature do not have known types".to_string()),
                                });
                            }
                            
                            check_double!(self, ty, sym.init.as_ref().unwrap().merge_and_full());
                            
                            sym.ty = Some(ty);
                        }
                    });
                });
            }
            Stmt::ConstDecl(c) => {
                symbol!((scope => c.symbol) as mut Variable, sym => {
                    debug_assert!(sym.cnst);
                    debug_assert!(sym.init.is_some());
                    debug_assert!(sym.ty.is_some());

                    if sym.constant.is_none() {
                        let ty = sym.init.as_mut().unwrap();
                        let ty = self.handle_expr(ty, scope)?.0;
                        if matches!(ty, Type::Never) {
                            return Err(ParseErr {
                                ty: ParseErrType::ModificationInConst,
                                ctx: sym.eq_tkn.clone().unwrap(),
                                hint: None,
                            });
                        }

                        let expected = sym.ty.as_ref().unwrap();
                        let ty = ty.try_cast_no_err(expected.clone());
                        check_double!(self, ty, sym.init.as_ref().unwrap().merge_and_full());
                        
                        if &ty != expected && !matches!(ty, Type::Unknown) {
                            return Err(ParseErr {
                                ty: ParseErrType::MismatchedTypes(sym.name.val.clone(), expected.clone(), ty.clone()),
                                ctx: sym.eq_tkn.clone().unwrap(),
                                hint: Some(format!("consider changing type of the variable: `let {}: {} {}`", sym.name.val, ty, TokCtx::merge(sym.eq_tkn.clone().unwrap(), sym.semi_tkn.clone()))),
                            });
                        }
                    }
                });
            }
            Stmt::Break(b) => {
                if !self.in_loop {
                    return Err(ParseErr {
                        ty: ParseErrType::LoopControlNotAllowed("break"),
                        ctx: b.break_tkn.clone(),
                        hint: Some("consider removing the erroneous `break` statement".to_string()),
                    });
                }
                self.loop_interrputed = true;
            }
            Stmt::Continue(c) => {
                if !self.in_loop {
                    return Err(ParseErr {
                        ty: ParseErrType::LoopControlNotAllowed("continue"),
                        ctx: c.continue_tkn.clone(),
                        hint: Some(
                            "consider removing the erroneous `continue` statement".to_string(),
                        ),
                    });
                }
                self.loop_interrputed = true;
            }

            // skipped yay! (actually not i have to do typechecks)
            // TODO: check types are valid for spriv
            Stmt::Input(_) => {}
            Stmt::Output(_) => {}
            Stmt::Provide(_) => {}
            Stmt::PushConstants(_) => {}
            Stmt::Uniform(_) => {}

            Stmt::Struct(s) => {
                let prev_this = self.this_allowed;
                let prev_init = self.cache_inits;
                self.this_allowed = true;
                self.cache_inits = false;
                self.this_types.push(s.symbol);
                for method in &mut s.methods {
                    self.handle_method_decl(method, &s.scope)?;
                }
                self.this_allowed = prev_this;
                self.cache_inits = prev_init;
                self.this_types.pop();
            }
            Stmt::Block(b) => {
                debug_assert!(!self.yielded);
                debug_assert!(!self.returned);
                debug_assert!(!self.loop_interrputed);

                let mut new_stmts = Vec::with_capacity(b.stmts.len());
                let mut halted = false;
                for mut stmt in b.stmts.drain(..) {
                    if !halted {
                        self.handle_stmt(&mut stmt, &b.scope)?;

                        new_stmts.push(stmt);

                        if self.yielded || self.returned || self.loop_interrputed {
                            halted = true;
                        }
                    } else if matches!(stmt, Stmt::Struct(_) | Stmt::MethodDecl(_)) {
                        self.handle_stmt(&mut stmt, &b.scope)?;

                        new_stmts.push(stmt);
                    }
                }
                b.stmts = new_stmts;
            }
            Stmt::Compound(c) => {
                // these fuckass expression blocks being able to halt the program means we cant even skip this
                debug_assert!(!self.yielded);
                debug_assert!(!self.returned);
                debug_assert!(!self.loop_interrputed);

                let mut new_stmts = Vec::with_capacity(c.components.len());
                for mut stmt in c.components.drain(..) {
                    self.handle_stmt(&mut stmt, scope)?;
                    new_stmts.push(stmt);

                    if self.yielded || self.returned || self.loop_interrputed {
                        break;
                    }
                }
                c.components = new_stmts;
            }
            Stmt::Expr(e) => {
                self.handle_expr(&mut e.expr, scope)?;
            }

            // ah the OH SO USEFUL semicolon expression which somehow STILL exists in this fuckass ast lmao
            Stmt::Semi(_) => {
                //  guys but what if this semicolon expression halts the program?!?!?
            }
        }

        Ok(())
    }

    fn handle_method_decl(
        &mut self,
        method: &mut MethodDeclStmt,
        scope: &SharedScope,
    ) -> parser::Result<()> {
        let (ty, ctx) = symbol!((scope => method.symbol) as Function, sym => {
            (sym.return_type.clone(), sym.fn_tkn.clone())
        });

        let prev_yieldable = self.yieldable;
        let prev_yield = self.yield_ty.take();
        let prev_yielded = self.yielded;
        let prev_returned = self.returned;
        let prev_loopi = self.loop_interrputed;
        let prev_loop = self.in_loop;
        self.yieldable = false;
        self.yielded = false;
        self.returned = false;
        self.loop_interrputed = false;
        self.in_loop = false;

        self.expected_returns.push(ty);

        self.handle_stmt(&mut method.block, &method.scope)?;

        let ty = self.expected_returns.pop().unwrap();

        if ty != Type::Void && !self.returned {
            return Err(ParseErr {
                ty: ParseErrType::MissingReturn,
                ctx,
                hint: Some("consider adding a return statement".to_string()),
            });
        }

        self.yieldable = prev_yieldable;
        self.yielded = prev_yielded;
        self.returned = prev_returned;
        self.yield_ty = prev_yield;
        self.loop_interrputed = prev_loopi;
        self.in_loop = prev_loop;

        Ok(())
    }

    // dear god save me this return type
    fn handle_expr_including_maybeuninit_variable(
        &mut self,
        expr: &mut Expr,
        scope: &SharedScope,
    ) -> parser::Result<Either<(Type, ExprFlavour), SymbolId>> {
        match expr {
            Expr::Variable(v) => Ok(Either::Right(v.ident.symbol)),
            e => {
                let ty = self.handle_expr(e, scope)?;
                Ok(Either::Left(ty))
            }
        }
    }

    fn handle_expr(
        &mut self,
        expr: &mut Expr,
        scope: &SharedScope,
    ) -> parser::Result<(Type, ExprFlavour)> {
        // TODO: improve error hints using new ITokenHolder
        match expr {
            Expr::Unary(a) => self.handle_un_op(a, scope),
            Expr::Binary(b) => self.handle_bin_op(b, scope),
            Expr::FnCall(f) => {
                let mut args = Vec::with_capacity(f.args.len());
                let mut components = Vec::with_capacity(f.args.len());

                let mut exterminate = false;

                for (mut arg, tkn) in f.args.drain(..) {
                    let (ty, _) = self.handle_expr(&mut arg, scope)?;
                    if matches!(ty, Type::Never) {
                        exterminate = true;
                        args.push((arg, tkn));
                        break;
                    }

                    components.push(ty);
                    args.push((arg, tkn));
                }

                let ty = symbol!((scope => f.ident.symbol) as Function, sym => {
                    if sym.params.len() > components.len() {
                        return Err(ParseErr {
                            ty: ParseErrType::IllegalParamCount("function", f.ident.val.clone(), sym.params.len(), components.len()),
                            ctx: f.close_tkn.clone(),
                            hint: Some("consider adding the missing parameters".to_string()),
                        })
                    } else if sym.params.len() < components.len() {
                        return Err(ParseErr {
                            ty: ParseErrType::IllegalParamCount("function", f.ident.val.clone(), sym.params.len(), components.len()),
                            ctx: args[sym.params.len() - 1].0.merge_and_full(),
                            hint: Some("consider removing trailing parameters".to_string()),
                        })
                    }

                    if exterminate {
                        *expr = Expr::Block(BlockExpr {
                            open_tkn: TokCtx::empty(),
                            scope: scope.clone(),
                            stmts: args.into_iter().map(|(expr, _)| Stmt::Expr(ExprStmt { expr, semi_tkn: TokCtx::empty() })).collect(),
                            close_tkn: TokCtx::empty(),
                            ty: Some(Type::Never),
                        });
                        return Ok((Type::Never, ExprFlavour::Lit));
                    }

                    f.args = args;

                    let fn_scope = &sym.scope;
                    for (idx, param) in sym.params.iter().enumerate() {
                        symbol!((fn_scope => *param) as FnParam, param => {
                            if param.ty != components[idx] {
                                return Err(ParseErr {
                                    ty: ParseErrType::MismatchedParam("function", f.ident.val.clone(), idx, param.ty.clone(), components[idx].clone()),
                                    ctx: f.args[idx].0.merge_and_full(),
                                    hint: Some(format!("consider changing the type of the parameter to be {}", param.ty)),
                                })
                            }
                        })
                    }

                    sym.return_type.clone()
                });

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::Access(a) => {
                let (parent, flavour) = self.handle_expr(&mut a.parent, scope)?;
                if matches!(parent, Type::Never) {
                    *expr = *a.parent.clone();
                    return Ok((Type::Never, flavour));
                }

                if let Some(symbol) = parent.struct_id() {
                    symbol!((scope => symbol) as Struct, sym => {
                        let Some(fields) = sym.resolved_fields.as_ref() else {
                            panic!("can we please crucify whoever made the stupid fuckass shitty const_eval it DOESNT FUCKING WORK!")
                        };

                        let Some((ty, id)) = fields.get(&a.child.val) else {
                            return Err(ParseErr {
                                hint: Some(format!("replace .{} with a different field", a.child.val)),
                                ty: ParseErrType::NoSuchField(sym.name.val.clone(), a.child.val.clone()),
                                ctx: a.child.tkn.clone(),
                            });
                        };

                        a.child.symbol = *id;
                        a.ty = Some(ty.clone());
                        a.parent_ty = Some(Either::Right(symbol));
                        Ok((ty.clone(), flavour))
                    })
                } else if let Type::Primitive(ref prim) = parent
                    && prim.ty.is_swizzleable()
                {
                    let swizzle_parts = a
                        .child
                        .val
                        .chars()
                        .map(|c| c.swizzle_part().ok_or(c))
                        .try_collect::<usize, Vec<_>, char>();
                    let parts = match swizzle_parts {
                        Ok(parts) => parts,
                        Err(e) => {
                            let corrected = a
                                .child
                                .val
                                .chars()
                                .filter(|c| c.swizzle_part().is_some())
                                .collect::<String>();
                            return Err(ParseErr {
                                ty: ParseErrType::IllegalSwizzleComponent(e),
                                ctx: a.child.tkn.clone(),
                                hint: Some(format!(
                                    "remove `{}` from swizzle: `.{}`",
                                    e, corrected
                                )),
                            });
                        }
                    };
                    if parts.len() > 4 {
                        let mut new_swizzle = a.child.val.clone();
                        new_swizzle.truncate(4);
                        return Err(ParseErr {
                            ty: ParseErrType::SwizzleTooLong,
                            ctx: a.child.tkn.clone(),
                            hint: Some(format!(
                                "consider removing trailing components from swizzle: `.{}`",
                                new_swizzle
                            )),
                        });
                    }

                    let ty: Type = match prim.ty.swizzle(parts) {
                        Ok(l) => l.into(),
                        Err(e) => {
                            let illegal_component = a.child.val[e..=e]
                                .chars()
                                .next()
                                .expect("this just shouldn't fail");
                            let max_size = prim.ty.outer_dim();
                            let corrected = a
                                .child
                                .val
                                .chars()
                                .filter(|c| {
                                    c.swizzle_part().expect("already checked this") < max_size
                                })
                                .collect::<String>();
                            return Err(ParseErr {
                                ty: ParseErrType::SwizzleComponentOutOfBounds(
                                    illegal_component,
                                    Type::Primitive(prim.clone()),
                                ),
                                ctx: a.child.tkn.clone(),
                                hint: Some(format!(
                                    "remove `{}` from swizzle: `.{}`",
                                    illegal_component, corrected
                                )),
                            });
                        }
                    };

                    a.ty = Some(ty.clone());
                    a.parent_ty = Some(Either::Left(prim.ty));

                    Ok((ty, flavour))
                } else {
                    return Err(ParseErr {
                        ty: ParseErrType::AccessNotAllowed(parent),
                        ctx: TokCtx::merge(a.dot_tkn.clone(), a.child.tkn.clone()),
                        hint: Some("try removing the access expression".to_string()),
                    });
                }
            }
            Expr::Variable(v) => {
                if let Some(res) = symbol!((scope => v.ident.symbol) try as Variable, sym => {
                    if !sym.initialized {
                        return Err(ParseErr {
                            ty: ParseErrType::MaybeUninit(v.ident.val.clone()),
                            ctx: v.ident.tkn.clone(),
                            hint: Some("you cannot use a variable before it is initialized".to_string()),
                        });
                    }

                    if let Some(ty) = sym.ty.clone() {
                        v.ty = Some(ty.clone());
                        Ok((ty, sym.cnst.yn(ExprFlavour::Const, ExprFlavour::Var)))
                    } else {
                        Err(ParseErr {
                            ty: ParseErrType::AmbiguousType(v.ident.val.clone()),
                            ctx: sym.name.tkn.clone(),
                            hint: Some(format!("consider adding a type to the declaration of `{}`: `let {}: <ty>;", v.ident.val, v.ident.val)),
                        })
                    }
                }) {
                    return res;
                }
                
                if let Some(res) = symbol!((scope => v.ident.symbol) try as Uniform, sym => {
                    v.ty = Some(sym.ty.clone());
                    v.flavour = VarFlavour::Uniform;
                    Ok((sym.ty.clone(), ExprFlavour::Uniform))
                }) {
                    return res;
                }
                
                macro_rules! io_symbol {
                    ($ty:ident, $flavour:ident) => {
                        if let Some(res) = symbol!((scope => v.ident.symbol) try as $ty, sym => {
                            let Some(ty) = sym.ty.clone() else {
                                panic!("typeless IO got past parser!");
                            };
                            v.flavour = VarFlavour::$ty;
                            v.ty = Some(ty.clone());
                            Ok((ty.clone(), ExprFlavour::$flavour))
                        }) {
                            return res;
                        }
                    };
                }

                io_symbol!(PushConstant, Const);
                io_symbol!(Input, Const);
                io_symbol!(Provide, Var);
                io_symbol!(Output, Var);

                symbol!((scope => v.ident.symbol) as FnParam, sym => {
                    v.ty = Some(sym.ty.clone());
                    Ok((sym.ty.clone(), ExprFlavour::Var))
                })
            }

            Expr::Literal(l) => {
                l.ty = Some(l.lit.ty());
                Ok((l.lit.ty(), ExprFlavour::Lit))
            }
            Expr::BuiltinFnCall(_) => self.handle_builtin_fn(expr, scope),
            Expr::Index(i) => {
                let mut nu = None;
                let (index, flavour) = match &mut *i.index {
                    Expr::Nonuniform(n) => {
                        nu = Some(n.nonuniform_tkn.clone());
                        i.index = n.expr.clone();
                        i.nonuniform = true;
                        self.handle_expr(&mut i.index, scope)?
                    }
                    e => self.handle_expr(e, scope)?,
                };
                if matches!(index, Type::Never) {
                    *expr = *i.array.clone();
                    return Ok((Type::Never, flavour));
                }

                if let Type::Primitive(prim) = index {
                    match prim.ty {
                        PrimitiveType::Int | PrimitiveType::UInt => {}
                        PrimitiveType::F32 | PrimitiveType::F64 => {
                            return Err(ParseErr {
                                ty: ParseErrType::IllegalArrayDim(prim.ty.into()),
                                // TODO: get better message when ITokenHolder
                                hint: Some(
                                    "try casting the size to a uint: `..[10.0 as uint]`"
                                        .to_string(),
                                ),
                                ctx: i.open_tkn.clone(),
                            });
                        }
                        t => {
                            return Err(ParseErr {
                                ty: ParseErrType::IllegalArrayDim(t.into()),
                                ctx: i.open_tkn.clone(),
                                hint: Some(
                                    "try replacing with a whole positive number: `...[10]`"
                                        .to_string(),
                                ),
                            });
                        }
                    }
                } else {
                    return Err(ParseErr {
                        ty: ParseErrType::IllegalArrayDim(index),
                        ctx: i.open_tkn.clone(),
                        hint: Some(
                            "try replacing with a whole positive number: `...[10]`".to_string(),
                        ),
                    });
                }

                let (ty, flavour) = self.handle_expr(&mut i.array, scope)?;
                if matches!(ty, Type::Never) {
                    *expr = *i.array.clone();
                    return Ok((Type::Never, flavour));
                }

                let Type::ArrayOf(ty) = ty else {
                    return Err(ParseErr {
                        ty: ParseErrType::NotAnArray,
                        ctx: i.open_tkn.clone(),
                        hint: Some(
                            "you may not array index something that isnt an array".to_string(),
                        ),
                    });
                };
                
                if i.nonuniform {
                    if flavour != ExprFlavour::Uniform {
                        return Err(ParseErr {
                            ty: ParseErrType::NotAllowed,
                            ctx: nu.unwrap_or(TokCtx::empty()),
                            hint: Some("nonuniform can only be used on arrays that originate from a uniform".to_string()),
                        })
                    }
                }

                i.ty = Some(*ty.component.clone());

                Ok((*ty.component, flavour))
            }
            Expr::TupleAccess(t) => {
                let (ty, flavour) = self.handle_expr(&mut t.tuple, scope)?;
                if matches!(ty, Type::Never) {
                    *expr = *t.tuple.clone();
                    return Ok((Type::Never, flavour));
                }

                let Type::Tuple(ty) = ty else {
                    return Err(ParseErr {
                        ty: ParseErrType::NotAnArray,
                        ctx: t.component_tkn.clone(),
                        hint: Some(
                            "you may not array index something that isnt an array".to_string(),
                        ),
                    });
                };

                if t.component as usize >= ty.types.len() {
                    return Err(ParseErr {
                        ty: ParseErrType::TupleIndexOutOfBounds(t.component, ty.types.len() as u32),
                        ctx: t.component_tkn.clone(),
                        hint: Some(format!(
                            "replace out of bounds literal `{}` with a number between `0` and `{}`",
                            t.component,
                            ty.types.len() - 1
                        )),
                    });
                }

                let ty = ty.types[t.component as usize].0.clone();

                t.ty = Some(ty.clone());
                Ok((ty, flavour))
            }

            Expr::PreFix(e) => {
                let (ty, flavour) = self.handle_expr(&mut e.expr, scope)?;
                if matches!(ty, Type::Never) {
                    *expr = *e.expr.clone();
                    return Ok((Type::Never, flavour));
                }

                if flavour != ExprFlavour::Var {
                    return Err(ParseErr {
                        ty: ParseErrType::NotAVariable,
                        ctx: e.op_tkn.clone(),
                        hint: Some(
                            "`++` and `--` require a mutable variable to modify".to_string(),
                        ),
                    });
                }

                if !ty.is_num() {
                    return Err(ParseErr {
                        ty: ParseErrType::CannotShorthandOp(ty),
                        ctx: e.op_tkn.clone(),
                        hint: Some(format!("{} can only be applied to numbers", e.op)),
                    });
                }

                e.ty = Some(ty.clone());

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::PostFix(e) => {
                let (ty, flavour) = self.handle_expr(&mut e.expr, scope)?;
                if matches!(ty, Type::Never) {
                    *expr = *e.expr.clone();
                    return Ok((Type::Never, flavour));
                }

                if flavour != ExprFlavour::Var {
                    return Err(ParseErr {
                        ty: ParseErrType::NotAVariable,
                        ctx: e.op_tkn.clone(),
                        hint: Some(
                            "`++` and `--` require a mutable variable to modify".to_string(),
                        ),
                    });
                }

                if !ty.is_num() {
                    return Err(ParseErr {
                        ty: ParseErrType::CannotShorthandOp(ty),
                        ctx: e.op_tkn.clone(),
                        hint: Some(format!("{} can only be applied to numbers", e.op)),
                    });
                }

                e.ty = Some(ty.clone());

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::Tuple(t) => {
                let mut args = Vec::with_capacity(t.args.len());
                let mut components = Vec::with_capacity(t.args.len());

                let mut exterminate = false;

                for (mut arg, tkn) in t.args.drain(..) {
                    let (ty, _) = self.handle_expr(&mut arg, scope)?;
                    if matches!(ty, Type::Never) {
                        exterminate = true;
                        args.push((arg, tkn));
                        break;
                    }

                    components.push((ty, tkn.clone()));
                    args.push((arg, tkn));
                }

                if exterminate {
                    *expr = Expr::Block(BlockExpr {
                        open_tkn: TokCtx::empty(),
                        scope: scope.clone(),
                        stmts: args
                            .into_iter()
                            .map(|(expr, _)| {
                                Stmt::Expr(ExprStmt {
                                    expr,
                                    semi_tkn: TokCtx::empty(),
                                })
                            })
                            .collect(),
                        close_tkn: TokCtx::empty(),
                        ty: Some(Type::Never),
                    });
                    return Ok((Type::Never, ExprFlavour::Lit));
                }

                t.args = args;

                let ty = Type::Tuple(TupleDef {
                    paren1_tok: t.open_tkn.clone(),
                    types: components,
                    paren2_tok: t.close_tkn.clone(),
                });

                t.ty = Some(ty.clone());

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::Array(a) => {
                let mut args = Vec::with_capacity(a.args.len());

                let mut component_ty = None;

                let mut exterminate = false;

                for (mut arg, tkn) in a.args.drain(..) {
                    let (ty, _) = self.handle_expr(&mut arg, scope)?;
                    if matches!(ty, Type::Never) {
                        exterminate = true;
                        args.push((arg, tkn));
                        break;
                    }

                    if let Some(ref expected) = component_ty {
                        if expected != &ty {
                            return Err(ParseErr {
                                ty: ParseErrType::ArrayTypeMismatch,
                                // TODO: fix tokens bro ts will print a horrible error message :skull:
                                ctx: a.open_tkn.clone(),
                                hint: Some(
                                    "replace erroneous type value with a different value"
                                        .to_string(),
                                ),
                            });
                        }
                    } else {
                        component_ty = Some(ty.clone());
                    }

                    args.push((arg, tkn));
                }

                if exterminate {
                    *expr = Expr::Block(BlockExpr {
                        open_tkn: TokCtx::empty(),
                        scope: scope.clone(),
                        stmts: args
                            .into_iter()
                            .map(|(expr, _)| {
                                Stmt::Expr(ExprStmt {
                                    expr,
                                    semi_tkn: TokCtx::empty(),
                                })
                            })
                            .collect(),
                        close_tkn: TokCtx::empty(),
                        ty: Some(Type::Never),
                    });
                    return Ok((Type::Never, ExprFlavour::Lit));
                }

                a.args = args;

                let ty = Type::ArrayOf(
                    ArrayType {
                        component: Box::new(component_ty.unwrap_or(Type::Never)),
                        brack1_tkn: a.open_tkn.clone(),
                        dimension: None,
                        evaluated: Some(a.args.len() as u32),
                        evaluated_tok: None,
                        brack2_tkn: a.close_tkn.clone(),
                        default_size: None,
                        default_size_tkn: None,
                        default_kw_tkn: None,
                    }
                    .into(),
                );

                a.ty = Some(ty.clone());

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::Assign(a) => {
                let either_or =
                    self.handle_expr_including_maybeuninit_variable(&mut a.lhs, scope)?;

                match either_or {
                    Either::Left((ty, flavour)) => {
                        
                        if matches!(ty, Type::Never) {
                            *expr = *a.lhs.clone();
                            return Ok((Type::Never, flavour));
                        }

                        if !matches!(flavour, ExprFlavour::Var | ExprFlavour::Uniform) {
                            return Err(ParseErr {
                                ty: ParseErrType::NotAVariable,
                                ctx: a.lhs.merge_and_full(),
                                hint: Some("you can only assign values to variables".to_string()),
                            });
                        }

                        let (mut value, flavour2) = self.handle_expr(&mut a.rhs, scope)?;
                        if matches!(value, Type::Never) {
                            *expr = Expr::Block(BlockExpr {
                                open_tkn: TokCtx::empty(),
                                scope: scope.clone(),
                                stmts: vec![
                                    Stmt::Expr(ExprStmt {
                                        expr: *a.lhs.clone(),
                                        semi_tkn: a.eq_tkn.clone(),
                                    }),
                                    Stmt::Expr(ExprStmt {
                                        expr: *a.rhs.clone(),
                                        semi_tkn: TokCtx::empty(),
                                    }),
                                ],
                                close_tkn: TokCtx::empty(),
                                ty: Some(Type::Never),
                            });
                            return Ok((Type::Never, flavour2));
                        }
                        
                        value = value.try_cast_no_err(ty.clone());

                        if ty != value && !matches!(value, Type::Unknown) {
                            return Err(ParseErr {
                                ctx: a.eq_tkn.clone(),
                                hint: Some(format!(
                                    "consider changing type of the expression to {ty}"
                                )),
                                ty: ParseErrType::MismatchedTypes("assign".to_string(), ty, value),
                            });
                        }
                        
                        check_double!(self, value, a.eq_tkn.clone());

                        Ok((value, ExprFlavour::Temp))
                    }
                    Either::Right(i) => {
                        macro_rules! try_symbol {
                            ($ty:ident $($try:tt)?) => {
                                symbol!((scope => i) $($try)? as mut $ty, sym => {
                                    if sym.cnst {
                                        return Err(ParseErr {
                                            ty: ParseErrType::NotMutable(sym.name.val.clone()),
                                            ctx: a.eq_tkn.clone(),
                                            hint: Some("as the name suggests, a constant is constant, and thus may not be modified".to_string()),
                                        });
                                    }

                                    let (mut value, flavour2) = self.handle_expr(&mut a.rhs, scope)?;
                                    if matches!(value, Type::Never) {
                                        *expr = Expr::Block(BlockExpr {
                                            open_tkn: TokCtx::empty(),
                                            scope: scope.clone(),
                                            stmts: vec![
                                                Stmt::Expr(ExprStmt {
                                                    expr: *a.lhs.clone(),
                                                    semi_tkn: a.eq_tkn.clone(),
                                                }),
                                                Stmt::Expr(ExprStmt {
                                                    expr: *a.rhs.clone(),
                                                    semi_tkn: TokCtx::empty(),
                                                }),
                                            ],
                                            close_tkn: TokCtx::empty(),
                                            ty: Some(Type::Never),
                                        });
                                        return Ok((Type::Never, flavour2));
                                    }

                                    if let Some(ty) = sym.ty.clone() {
                                        value = value.try_cast_no_err(ty.clone());

                                        if ty != value && !matches!(value, Type::Unknown) {
                                            return Err(ParseErr {
                                                ctx: a.eq_tkn.clone(),
                                                hint: Some(format!("consider changing type of the expression to {ty}")),
                                                ty: ParseErrType::MismatchedTypes(sym.name.val.clone(), ty, value),
                                            })
                                        }
                                    } else {
                                        if matches!(value, Type::Unknown) {
                                            return Err(ParseErr {
                                                ty: ParseErrType::TypeAnnotationsNeeded,
                                                ctx: sym.name.tkn.clone(),
                                                hint: Some("Functions called using the `force_unsupported_functions` feature do not have known types".to_string()),
                                            });
                                        }
                                        sym.ty = Some(value.clone());
                                    }

                                    if !sym.initialized && self.cache_inits {
                                        sym.initialized = true;
                                        self.inits.last_mut().unwrap().push(i);
                                    }

                                    if let Type::Primitive(p) = &value {
                                        if p.ty.primitive_ty() == PrimitivePrimitiveType::F64 && !self.allow_doubles {
                                            return Err(ParseErr {
                                                ty: ParseErrType::DoublesDisabled,
                                                ctx: a.eq_tkn.clone(),
                                                hint: Some("Consider either allowing long floats via the compiler feature or not using them".to_string())
                                            })
                                        }
                                    }

                                    Ok((value, ExprFlavour::Temp))
                                })
                            }
                        }

                        if let Some(res) = symbol!((scope => i) try as mut Uniform, sym => {
                            let (mut value, flavour2) = self.handle_expr(&mut a.rhs, scope)?;
                            if matches!(value, Type::Never) {
                                *expr = Expr::Block(BlockExpr {
                                    open_tkn: TokCtx::empty(),
                                    scope: scope.clone(),
                                    stmts: vec![
                                        Stmt::Expr(ExprStmt {
                                            expr: *a.lhs.clone(),
                                            semi_tkn: a.eq_tkn.clone(),
                                        }),
                                        Stmt::Expr(ExprStmt {
                                            expr: *a.rhs.clone(),
                                            semi_tkn: TokCtx::empty(),
                                        }),
                                    ],
                                    close_tkn: TokCtx::empty(),
                                    ty: Some(Type::Never),
                                });
                                return Ok((Type::Never, flavour2));
                            }

                            value = value.try_cast_no_err(sym.ty.clone());

                            if sym.ty != value && !matches!(value, Type::Unknown) {
                                return Err(ParseErr {
                                    ctx: a.eq_tkn.clone(),
                                    hint: Some(format!("consider changing type of the expression to {}", sym.ty)),
                                    ty: ParseErrType::MismatchedTypes("assign".to_string(), sym.ty.clone(), value),
                                })
                            }

                            if let Type::Primitive(p) = &value {
                                if p.ty.primitive_ty() == PrimitivePrimitiveType::F64 && !self.allow_doubles {
                                    return Err(ParseErr {
                                        ty: ParseErrType::DoublesDisabled,
                                        ctx: a.eq_tkn.clone(),
                                        hint: Some("Consider either allowing long floats via the compiler feature or not using them".to_string())
                                    })
                                }
                            }

                            Ok((value, ExprFlavour::Temp))
                        }) {
                            return res;
                        }

                        if let Some(ret) = try_symbol!(PushConstant try) {
                            return ret;
                        }

                        if let Some(ret) = try_symbol!(Input try) {
                            return ret;
                        }

                        if let Some(ret) = try_symbol!(Provide try) {
                            return ret;
                        }

                        if let Some(ret) = try_symbol!(Output try) {
                            return ret;
                        }

                        try_symbol!(Variable)
                    }
                }
            }
            Expr::AccessFnCall(a) => {
                let mut args = Vec::with_capacity(a.args.len());
                let mut components = Vec::with_capacity(a.args.len());

                let mut exterminate = false;

                for (mut arg, tkn) in a.args.drain(..) {
                    let (ty, _) = self.handle_expr(&mut arg, scope)?;
                    if matches!(ty, Type::Never) {
                        exterminate = true;
                        args.push((arg, tkn));
                        break;
                    }

                    components.push((ty, tkn.clone()));
                    args.push((arg, tkn));
                }

                let (parent, flavour) = self.handle_expr(&mut a.parent, scope)?;
                if matches!(parent, Type::Never) {
                    *expr = *a.parent.clone();
                    return Ok((Type::Never, flavour));
                }

                let Some(symbol) = parent.struct_id() else {
                    return Err(ParseErr {
                        ty: ParseErrType::IllegalAccessFunctionCall,
                        ctx: a.ident.tkn.clone(),
                        hint: Some("consider removing this erroneous function call".to_string()),
                    });
                };
                
                a.parent_id = symbol;

                let ty = symbol!((scope => symbol) as Struct, sym => {
                    let fn_id = sym.internal_scope.borrow().resolve_symbol_id(&a.ident.downgrade(), SymbolSpecies::Fn)?;
                    a.ident.symbol = fn_id;

                    symbol!((scope => fn_id) as Function, sym => {
                        if sym.params.len() != components.len() {
                            return Err(ParseErr {
                                ty: ParseErrType::IllegalParamCount("function", a.ident.val.clone(), sym.params.len(), components.len()),
                                ctx: a.ident.tkn.clone(),
                                hint: Some((sym.params.len() > components.len()).yn("consider adding the missing parameters", "consider removing trailing parameters").to_string()),
                            })
                        }

                        if exterminate {
                            *expr = Expr::Block(BlockExpr {
                                open_tkn: TokCtx::empty(),
                                scope: scope.clone(),
                                stmts: args.into_iter().map(|(expr, _)| Stmt::Expr(ExprStmt { expr, semi_tkn: TokCtx::empty() })).collect(),
                                close_tkn: TokCtx::empty(),
                                ty: Some(Type::Never),
                            });
                            return Ok((Type::Never, ExprFlavour::Lit));
                        }

                        a.args = args;

                        let fn_scope = &sym.scope;
                        for (idx, param) in sym.params.iter().enumerate() {
                            symbol!((fn_scope => *param) as FnParam, param => {
                                if param.ty != components[idx].0 {
                                    // TODO: same todo as like all the others in this file
                                    return Err(ParseErr {
                                        ty: ParseErrType::MismatchedParam("function", a.ident.val.clone(), idx, param.ty.clone(), components[idx].0.clone()),
                                        ctx: a.ident.tkn.clone(),
                                        hint: Some(format!("consider changing the type of the parameter to be {}", param.ty)),
                                    })
                                }
                            })
                        }

                        sym.return_type.clone()
                    })
                });

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::This(t) => {
                if !self.this_allowed || self.this_types.is_empty() {
                    return Err(ParseErr {
                        ty: ParseErrType::NotThisable,
                        ctx: t.this_tkn.clone(),
                        hint: Some(
                            "`this` may only be used in functions directly on a struct".to_string(),
                        ),
                    });
                }

                let sym = *self.this_types.last().unwrap();
                let ty = symbol!((scope => sym) as Struct, sym => {
                    Type::StructRef(StructRef {
                        sym: sym.name.symbol,
                        name_tkn: sym.name.tkn.clone(),
                        debug_name: sym.name.val.clone(),
                    })
                });

                t.ty = Some(ty.clone());
                Ok((ty, ExprFlavour::Var))
            }
            Expr::As(a) => {
                let (from, flavour) = self.handle_expr(&mut a.expr, scope)?;
                if matches!(from, Type::Never) {
                    *expr = *a.expr.clone();
                    return Ok((Type::Never, flavour));
                }

                let Type::Primitive(ref to) = a.target_ty else {
                    return Err(ParseErr {
                        ty: ParseErrType::CannotCastToType(a.target_ty.clone()),
                        ctx: a.as_tkn.clone(),
                        hint: Some(
                            "only primitive types like `int` or `f32` may be used as cast targets"
                                .to_string(),
                        ),
                    });
                };

                let Type::Primitive(from) = from else {
                    return Err(ParseErr {
                        ty: ParseErrType::CannotCastFromType(from),
                        ctx: a.as_tkn.clone(),
                        hint: Some(
                            "only primitive types like `int` or `f32` may be cast".to_string(),
                        ),
                    });
                };

                if !from.ty.is_castable(to.ty) {
                    let hint = if let Some(middleman) = from.ty.in_between_cast_type(to.ty) {
                        Some(format!(
                            "try adding an in between cast: `... as {} as {}`",
                            middleman, to.ty
                        ))
                    } else {
                        None
                    };

                    return Err(ParseErr {
                        ty: ParseErrType::InvalidCast(from.ty, to.ty),
                        ctx: a.as_tkn.clone(),
                        hint,
                    });
                }

                Ok((Type::Primitive(to.clone()), ExprFlavour::Temp))
            }
            Expr::Construct(c) => {
                let mut fields = Vec::with_capacity(c.fields.len());
                let mut components = Vec::with_capacity(c.fields.len());

                let mut exterminate = false;

                for (mut arg, tkn) in c.fields.drain(..) {
                    let (ty, _) = self.handle_expr(&mut arg.expr, scope)?;
                    if matches!(ty, Type::Never) {
                        exterminate = true;
                        fields.push((arg, tkn));
                        break;
                    }

                    components.push((ty, arg.name.clone()));
                    fields.push((arg, tkn));
                }

                if exterminate {
                    *expr = Expr::Block(BlockExpr {
                        open_tkn: TokCtx::empty(),
                        scope: scope.clone(),
                        stmts: fields
                            .into_iter()
                            .map(|(expr, _)| {
                                Stmt::Expr(ExprStmt {
                                    expr: *expr.expr,
                                    semi_tkn: expr.colon_tkn,
                                })
                            })
                            .collect(),
                        close_tkn: TokCtx::empty(),
                        ty: Some(Type::Never),
                    });
                    return Ok((Type::Never, ExprFlavour::Lit));
                }

                c.fields = fields;

                symbol!((scope => c.name.symbol) as mut Struct, sym => {
                    let Some(fields) = sym.resolved_fields.as_ref() else {
                        panic!("uhhhh this is not good please kill me");
                    };

                    let mut remaining_fields = fields.clone();
                    let mut existing_fields = HashSet::with_capacity(remaining_fields.len());

                    for (i, (ty, field)) in components.into_iter().enumerate() {
                         if !existing_fields.insert(field.val.clone()) {
                            return Err(ParseErr {
                                hint: Some(format!("remove `{}: ...`", field.val)),
                                ty: ParseErrType::DuplicateField(c.name.val.clone(), field.val),
                                ctx: field.tkn.clone(),
                            })
                        }

                        if let Some((expected_type, id)) = remaining_fields.remove(&field.val) {
                            if expected_type != ty {
                                return Err(ParseErr {
                                    ty: ParseErrType::TypeError(expected_type, ty.clone()),
                                    ctx: field.tkn.clone(),
                                    hint: Some(format!("change type of `{}` to `{}`", field.val, ty)),
                                })
                            }

                            c.fields[i].0.name.symbol = id;
                        } else {
                            return Err(ParseErr {
                                hint: Some(format!("remove `{}: ...`", field.val)),
                                ty: ParseErrType::NoSuchField(c.name.val.clone(), field.val),
                                ctx: field.tkn.clone(),
                            })
                        }
                    }

                    if !remaining_fields.is_empty() {
                        let remaining = remaining_fields.into_keys().collect::<Vec<_>>();
                        return Err(ParseErr {
                            ty: ParseErrType::MissingFields(c.name.val.clone(), remaining),
                            ctx: c.brace2_tkn.clone(),
                            hint: Some("try adding the missing fields to constructor".to_string()),
                        })
                    }
                });

                let ty = Type::StructRef(StructRef {
                    sym: c.name.symbol,
                    name_tkn: c.name.tkn.clone(),
                    debug_name: c.name.val.clone(),
                });

                c.ty = Some(ty.clone());

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::Constructor(c) => {
                let mut args = Vec::with_capacity(c.args.len());
                let mut components = Vec::with_capacity(c.args.len());

                let mut exterminate = false;

                for (mut arg, tkn) in c.args.drain(..) {
                    let (ty, _) = self.handle_expr(&mut arg, scope)?;
                    if matches!(ty, Type::Never) {
                        exterminate = true;
                        args.push((arg, tkn));
                        break;
                    }

                    components.push(ty);
                    args.push((arg, tkn));
                }

                if exterminate {
                    *expr = Expr::Block(BlockExpr {
                        open_tkn: TokCtx::empty(),
                        scope: scope.clone(),
                        stmts: args
                            .into_iter()
                            .map(|(expr, _)| {
                                Stmt::Expr(ExprStmt {
                                    expr,
                                    semi_tkn: TokCtx::empty(),
                                })
                            })
                            .collect(),
                        close_tkn: TokCtx::empty(),
                        ty: Some(Type::Never),
                    });
                    return Ok((Type::Never, ExprFlavour::Lit));
                }

                c.args = args;

                symbol!((scope => c.ident.symbol) as mut Struct, sym => {
                    if components.len() != sym.fields.len() {
                        return Err(ParseErr {
                            ty: ParseErrType::IllegalParamCount("constructor", c.ident.val.clone(), sym.fields.len(), components.len()),
                            ctx: c.ident.tkn.clone(),
                            hint: None,
                        })
                    }
                    let struct_scope = &sym.internal_scope;
                    for (idx, param) in sym.fields.iter().enumerate() {
                        symbol!((struct_scope => *param) as Field, param => {
                            if param.ty != components[idx] {
                                // TODO: same todo as like all the others in this file
                                return Err(ParseErr {
                                    ty: ParseErrType::MismatchedParam("constructor", c.ident.val.clone(), idx, param.ty.clone(), components[idx].clone()),
                                    ctx: c.ident.tkn.clone(),
                                    hint: Some(format!("consider changing the type of the parameter to be {}", param.ty)),
                                })
                            }
                        })
                    }
                });

                let ty = Type::StructRef(StructRef {
                    sym: c.ident.symbol,
                    name_tkn: c.ident.tkn.clone(),
                    debug_name: c.ident.val.clone(),
                });

                c.ty = Some(ty.clone());

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::Block(b) => {
                if self.returned || self.loop_interrputed {
                    return Ok((Type::Never, ExprFlavour::Const));
                }

                // im like 70% sure this is true, it makes sense in my brain but it feels feeble and fragile :wilted_rose:
                debug_assert!(!self.yielded);

                let prev_yieldable = self.yieldable;
                let prev_yield = self.yield_ty.take();
                self.yieldable = true;

                let mut new_stmts = Vec::with_capacity(b.stmts.len());
                let mut halted = false;
                for mut stmt in b.stmts.drain(..) {
                    if !halted {
                        self.handle_stmt(&mut stmt, &b.scope)?;

                        new_stmts.push(stmt);

                        if self.yielded || self.returned || self.loop_interrputed {
                            halted = true;
                        }
                    } else if matches!(stmt, Stmt::Struct(_) | Stmt::MethodDecl(_)) {
                        self.handle_stmt(&mut stmt, &b.scope)?;

                        new_stmts.push(stmt);
                    }
                }
                b.stmts = new_stmts;

                let ty = if self.yielded {
                    self.yield_ty.take().unwrap()
                } else if self.loop_interrputed || self.returned {
                    Type::Never
                } else {
                    Type::Void
                };

                self.yieldable = prev_yieldable;
                self.yield_ty = prev_yield;
                self.yielded = false;

                b.ty = Some(ty.clone());

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::If(i) => {
                if self.returned || self.loop_interrputed {
                    return Ok((Type::Never, ExprFlavour::Const));
                }

                let (ty, flavour) = self.handle_expr(&mut i.cond, scope)?;

                if matches!(ty, Type::Never) {
                    *expr = *i.cond.clone();
                    return Ok((Type::Never, flavour));
                }

                if ty != PrimitiveType::Bool.into() {
                    return Err(ParseErr {
                        ty: ParseErrType::IllegalConditionType(ty),
                        ctx: (TokCtx::merge(i.l_paren.clone(), i.r_paren.clone())),
                        hint: Some("conditions must always resolve to a boolean".to_string()),
                    });
                }

                debug_assert!(!self.yielded);

                let prev_yieldable = self.yieldable;
                let prev_yield = self.yield_ty.take();
                self.yieldable = true;

                let prev = self.push_branch();
                self.handle_stmt(&mut i.branch, scope)?;
                let a = self.pop_branch(prev);
                self.janitor.clean_inits(&a);

                debug_assert!(!self.returned || !self.yielded);
                let true_yielded = self.yielded;
                let true_returned = self.returned;
                let true_loopi = self.loop_interrputed;
                self.yielded = false;
                self.returned = false;
                self.loop_interrputed = false;

                let prev = self.push_branch();
                self.handle_stmt(&mut i.else_branch, scope)?;
                debug_assert!(!self.returned || !self.yielded);
                let else_yielded = self.yielded;
                self.yielded = (true_yielded || true_returned)
                    && (self.yielded || self.returned)
                    && (self.yielded || true_yielded);
                self.loop_interrputed = (true_loopi || true_returned)
                    && (self.loop_interrputed || self.returned)
                    && (self.loop_interrputed || true_loopi);
                self.returned &= true_returned;

                let b = self.pop_branch(prev);
                let mut keep = self.janitor.clean_unique_inits(a, b);

                if self.cache_inits {
                    self.inits.last_mut().unwrap().append(&mut keep);
                }

                if !self.yielded && (true_yielded | else_yielded) {
                    if self.yield_ty.as_ref().unwrap() != &Type::Void {
                        return Err(ParseErr {
                            ty: ParseErrType::IfBranchReturnMismatch,
                            hint: Some(
                                "consider adding a `yield` statement to both branches".to_string(),
                            ),
                            ctx: i.if_tkn.clone(),
                        });
                    }
                }

                let ty = if self.yielded {
                    self.yield_ty.take().unwrap()
                } else if self.loop_interrputed || self.returned {
                    Type::Never
                } else {
                    Type::Void
                };

                self.yieldable = prev_yieldable;
                self.yield_ty = prev_yield;
                self.yielded = false;

                i.ty = Some(ty.clone());

                Ok((ty, ExprFlavour::Temp))
            }
            Expr::Ternary(t) => {
                if self.returned || self.loop_interrputed || self.yielded {
                    return Ok((Type::Never, ExprFlavour::Const));
                }

                let (ty, flavour) = self.handle_expr(&mut t.cond, scope)?;

                if matches!(ty, Type::Never) {
                    *expr = *t.cond.clone();
                    return Ok((Type::Never, flavour));
                }

                if ty != PrimitiveType::Bool.into() {
                    return Err(ParseErr {
                        ty: ParseErrType::IllegalConditionType(ty),
                        ctx: t.question_tkn.clone(),
                        hint: Some("conditions must always resolve to a boolean".to_string()),
                    });
                }

                debug_assert!(!self.yielded);

                let prev = self.push_branch();
                let (yes_ty, yes_flavour) = self.handle_expr(&mut t.yes, scope)?;
                let a = self.pop_branch(prev);
                self.janitor.clean_inits(&a);

                debug_assert!(!self.returned || !self.yielded);
                let true_yielded = self.yielded;
                let true_returned = self.returned;
                let true_loopi = self.loop_interrputed;
                self.yielded = false;
                self.returned = false;
                self.loop_interrputed = false;

                let prev = self.push_branch();
                let (no_ty, no_flavour) = self.handle_expr(&mut t.no, scope)?;
                debug_assert!(!self.returned || !self.yielded);
                self.yielded = (true_yielded || true_returned)
                    && (self.yielded || self.returned)
                    && (self.yielded || true_yielded);
                self.loop_interrputed = (true_loopi || true_returned)
                    && (self.loop_interrputed || self.returned)
                    && (self.loop_interrputed || true_loopi);
                self.returned &= true_returned;

                let b = self.pop_branch(prev);
                let mut keep = self.janitor.clean_unique_inits(a, b);

                if self.cache_inits {
                    self.inits.last_mut().unwrap().append(&mut keep);
                }

                if self.returned || self.loop_interrputed || self.yielded {
                    return Ok((Type::Never, ExprFlavour::Const));
                }

                if yes_ty != no_ty {
                    return Err(ParseErr {
                        ty: ParseErrType::TetrahedronReturnMismatch(yes_ty, no_ty),
                        hint: Some("consider changing the types of the expressions in the tetrahedron operator".to_string()),
                        ctx: t.colon_tkn.clone(),
                    });
                }

                t.ty = Some(yes_ty.clone());

                Ok((yes_ty, yes_flavour.merge(no_flavour)))
            }

            Expr::Nonuniform(n) => Err(ParseErr {
                ty: ParseErrType::NotAllowed,
                ctx: n.nonuniform_tkn.clone(),
                hint: None,
            }),
        }
    }

    #[allow(unused)]
    fn handle_un_op(
        &mut self,
        expr: &mut UnaryExpr,
        scope: &SharedScope,
    ) -> parser::Result<(Type, ExprFlavour)> {
        let (ty, flavour) = self.handle_expr(&mut expr.expr, scope)?;
        expr.ty = Some(ty.clone());
        if matches!(ty, Type::Never) {
            return Ok((Type::Never, flavour));
        }

        match &expr.op {
            Operator::Minus => {
                check_primitives!(
                    ty,
                    expr.op_tkn.clone(),
                    "Try negating a type such as f32, ivec4, dmat4x2",
                    (
                        Int, F32, F64, Vec2, IVec2, DVec2, Vec3, IVec3, DVec3, Vec4, IVec4, DVec4,
                        Mat2, Mat3, Mat4, Mat2x3, Mat2x4, Mat3x2, Mat3x4, Mat4x2, Mat4x3, DMat2,
                        DMat3, DMat4, DMat2x3, DMat2x4, DMat3x2, DMat3x4, DMat4x2, DMat4x2
                    )
                )
            }
            Operator::BitNegate => {
                check_primitives!(
                    ty,
                    expr.op_tkn.clone(),
                    "Try negating a type such as int, uvec4, ivec3",
                    (Int, UInt, IVec2, UVec2, IVec3, UVec3, IVec4, UVec4)
                )
            }
            Operator::Not => {
                check_primitives!(
                    ty,
                    expr.op_tkn.clone(),
                    "Try negating a type such as bool, bvec3, bvec4",
                    (Bool, BVec2, BVec3, BVec4)
                )
            }
            op => unreachable!("parser generated unary expr with illegal operator '{}'", op),
        }
    }

    fn handle_bin_op(
        &mut self,
        expr: &mut BinExpr,
        scope: &SharedScope,
    ) -> parser::Result<(Type, ExprFlavour)> {
        let (lhs_ty, lhs_flavour) = self.handle_expr(&mut expr.lhs, scope)?;
        if matches!(lhs_ty, Type::Never) {
            expr.ty = Some(lhs_ty);
            return Ok((Type::Never, lhs_flavour));
        }
        let (mut rhs_ty, rhs_flavour) = self.handle_expr(&mut expr.rhs, scope)?;
        if matches!(rhs_ty, Type::Never) {
            if matches!(expr.op, Operator::And | Operator::Or) {
                rhs_ty = PrimitiveType::Bool.into();
            } else {
                expr.ty = Some(rhs_ty);
                return Ok((Type::Never, rhs_flavour));
            }
        }

        if matches!(expr.op, Operator::EqEq | Operator::Neq) {
            let (lhs_ty, rhs_ty) = match (lhs_ty, rhs_ty) {
                (Type::Primitive(mut lhs_ty), Type::Primitive(mut rhs_ty)) => {
                    let (lhs, rhs) =
                        PrimitiveType::try_cast(lhs_ty.ty, rhs_ty.ty).map_err(|t| ParseErr {
                            ty: t,
                            ctx: expr.op_tkn.clone(),
                            hint: Some("try using types that can be implicitly cast".to_string()),
                        })?;
                    lhs_ty.ty = lhs;
                    rhs_ty.ty = rhs;
                    (Type::Primitive(lhs_ty), Type::Primitive(rhs_ty))
                }
                a => a,
            };
            return if lhs_ty == rhs_ty {
                Ok((PrimitiveType::Bool.into(), ExprFlavour::Temp))
            } else {
                Err(ParseErr {
                    ty: ParseErrType::InvalidBinaryOperationForTypes(lhs_ty, rhs_ty, expr.op),
                    hint: Some("Cannot compare two values not of the same type".to_string()),
                    ctx: expr.op_tkn.clone(),
                })
            };
        } else if expr.op == Operator::Merge {
            return if let Type::Tuple(mut lhs) = lhs_ty {
                if let Type::Tuple(mut rhs) = rhs_ty {
                    lhs.types.append(&mut rhs.types);
                    let ty = Type::Tuple(lhs);
                    expr.ty = Some(ty.clone());
                    Ok((ty, ExprFlavour::Temp))
                } else {
                    lhs.types.push((rhs_ty, None));
                    let ty = Type::Tuple(lhs);
                    expr.ty = Some(ty.clone());
                    Ok((ty, ExprFlavour::Temp))
                }
            } else if let Type::Tuple(mut rhs) = rhs_ty {
                rhs.types.insert(0, (lhs_ty, None));
                let ty = Type::Tuple(rhs);
                expr.ty = Some(ty.clone());
                Ok((ty, ExprFlavour::Temp))
            } else {
                if let Some(res) = {
                    let (lhs, rhs) =
                        Type::try_cast(lhs_ty.clone(), rhs_ty.clone()).map_err(|t| ParseErr {
                            ty: t,
                            ctx: expr.op_tkn.clone(),
                            hint: Some("try using types that can be implicitly cast".to_string()),
                        })?;

                    let (Type::Primitive(lhs), Type::Primitive(rhs)) = (lhs, rhs) else {
                        unreachable!()
                    };

                    if let (Some(lhs_size), Some(rhs_size)) =
                        (lhs.ty.single_vec_size(), rhs.ty.single_vec_size())
                    {
                        let resolved_size = lhs_size + rhs_size;

                        // TODO: error message
                        if resolved_size > 4 {
                            return Err(ParseErr {
                                ty: ParseErrType::MergeOutOfBounds,
                                ctx: expr.op_tkn.clone(),
                                hint: Some("max size for vector types is 4, if you intended to make a tuple, make it explicit by merging with an empty tuple first: `() <- a <- b`".to_string()),
                            });
                        }

                        macro_rules! merge {
                        (
                            $(($prim:ident => ($t2:ident, $t3:ident, $t4:ident))),*
                        ) => {
                            match lhs.ty.primitive_ty() {
                                $(PrimitivePrimitiveType::$prim => match resolved_size {
                                    2 => PrimitiveType::$t2,
                                    3 => PrimitiveType::$t3,
                                    4 => PrimitiveType::$t4,
                                    _ => unsafe { unreachable_unchecked() }
                                }),*
                            }
                        };
                    }

                        let ty: Type = merge!(
                            (F32 => (Vec2, Vec3, Vec4)),
                            (F64 => (DVec2, DVec3, DVec4)),
                            (Int => (IVec2, IVec3, IVec4)),
                            (UInt => (UVec2, UVec3, UVec4)),
                            (Bool => (BVec2, BVec3, BVec4))
                        )
                        .into();

                        expr.ty = Some(ty.clone());

                        Some((ty, ExprFlavour::Temp))
                    } else {
                        None
                        // begone
                        // return Err(ParseErr {
                        //     ty: ParseErrType::InvalidBinaryOperationForTypes(lhs.ty.into(), rhs.ty.into(), expr.op),
                        //     ctx: expr.op_tkn.clone(),
                        //     hint: Some("the merge operator can only be applied to tuples and scalar/vector types".to_string()),
                        // });
                    }
                } {
                    Ok(res)
                } else {
                    Ok((
                        Type::Tuple(TupleDef {
                            paren1_tok: TokCtx::empty(),
                            types: vec![(lhs_ty, None), (rhs_ty, None)],
                            paren2_tok: TokCtx::empty(),
                        }),
                        ExprFlavour::Temp,
                    ))
                }
            };
        }

        let (lhs, rhs) = match (lhs_ty, rhs_ty) {
            (Type::Primitive(lhs), Type::Primitive(rhs)) => (lhs.ty, rhs.ty),
            (lhs_ty, rhs_ty) => {
                return Err(ParseErr {
                    ty: ParseErrType::InvalidBinaryOperationForTypes(lhs_ty, rhs_ty, expr.op),
                    hint: Some(
                        "Binary operators cannot function on non primitive types".to_string(),
                    ),
                    ctx: expr.op_tkn.clone(),
                });
            }
        };

        let op = expr.op;

        let model_error = ParseErr {
            ty: ParseErrType::InvalidBinaryOperationForTypes(lhs.into(), rhs.into(), op),
            hint: Some(format!("Try using valid types for the `{op}` operator")),
            ctx: expr.op_tkn.clone(),
        };

        macro_rules! casted {
            () => {
                PrimitiveType::try_cast(lhs, rhs).map_err(|t| ParseErr {
                    ty: t,
                    ctx: expr.op_tkn.clone(),
                    hint: Some("try using types that can be implicitly cast".to_string()),
                })?
            };
        }

        // TODO: error message?
        macro_rules! require_exact {
            ($lhs:ident, $rhs:ident, ($($ty:ident),*)) => {
                match ($lhs, $rhs) {
                    $(
                        (PrimitiveType::$ty, PrimitiveType::$ty) => {
                            expr.ty = Some(PrimitiveType::$ty.into());
                            Ok((PrimitiveType::$ty.into(), ExprFlavour::Temp))
                        }
                    )*
                    _ => {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes($lhs.into(), $rhs.into(), op),
                            hint: Some(format!("Try removing the {op} operator or changing the types of the operands")),
                            ctx: expr.op_tkn.clone(),
                        })
                    }
                }
            };

            ($lhs:ident, $rhs:ident, ($($ty:ident),*) => $ret:ident) => {
                match ($lhs, $rhs) {
                    $(
                        (PrimitiveType::$ty, PrimitiveType::$ty) => {
                            expr.ty = Some(PrimitiveType::$ret.into());
                            Ok((PrimitiveType::$ret.into(), ExprFlavour::Temp))
                        }
                    )*
                    _ => {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes($lhs.into(), $rhs.into(), op),
                            hint: Some(format!("Try removing the {op} operator or changing the types of the operands")),
                            ctx: expr.op_tkn.clone(),
                        })
                    }
                }
            };
        }

        macro_rules! shift {
            (
                ($ga:ident, $gb:ident),
                ($($ts:ident),*),
                ($($tma:ident),*),
                ($($tmb:ident => ($($tm:ident),*)),*)
            ) => {
                shift!(
                    @construct
                    ($($ts => ($ga, $gb)),*),
                    ($($tma => ($ga, $gb)),*),
                    ($($tmb => ($($tm),*)),*)
                )
            };

            (
                @construct
                ($($ts:ident => ($($tsa:ident),*)),*),
                ($($tma:ident => ($($tsb:ident),*)),*),
                ($($tmb:ident => ($($tm:ident),*)),*)
            ) => {
                shift!(
                    @build
                    (
                        $($( ($ts, $tsa) ),*,)*
                        $($( ($tma, $tsb) ),*,)*
                        $($( ($tmb, $tm) ),*),*
                    )
                )
            };

            (
                @build
                ($(($a:ident, $b:ident)),*)
            ) => {
                match (lhs, rhs) {
                    $(
                        (PrimitiveType::$a, PrimitiveType::$b) => Ok((PrimitiveType::$a.into(), ExprFlavour::Temp)),
                    )*

                    (a, b) => {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes(a.into(), b.into(), op),
                            hint: Some(format!("Try removing the {op} operator or changing the types of the operands")),
                            ctx: expr.op_tkn.clone(),
                        })
                    }
                }
            };
        }

        macro_rules! multi_type_binop {
            (
                $lhs:ident, $rhs:ident,
                ($($t1:ident),*),
                ($($t2:ident),*),
                ($($t3:ident),*),
                ($($t4:ident),*)
            ) => {{
                match ($lhs, $rhs) {
                    $(
                        (PrimitiveType::$t1, PrimitiveType::$t1) => Ok(PrimitiveType::$t1),
                        (PrimitiveType::$t1, PrimitiveType::$t2) => Ok(PrimitiveType::$t2),
                        (PrimitiveType::$t1, PrimitiveType::$t3) => Ok(PrimitiveType::$t3),
                        (PrimitiveType::$t1, PrimitiveType::$t4) => Ok(PrimitiveType::$t4)
                    ),*,
                    $(
                        (PrimitiveType::$t2, PrimitiveType::$t2) => Ok(PrimitiveType::$t2),
                        (PrimitiveType::$t2, PrimitiveType::$t1) => Ok(PrimitiveType::$t2)
                    ),*,
                    $(
                        (PrimitiveType::$t3, PrimitiveType::$t3) => Ok(PrimitiveType::$t3),
                        (PrimitiveType::$t3, PrimitiveType::$t1) => Ok(PrimitiveType::$t3)
                    ),*,
                    $(
                        (PrimitiveType::$t4, PrimitiveType::$t4) => Ok(PrimitiveType::$t4),
                        (PrimitiveType::$t4, PrimitiveType::$t1) => Ok(PrimitiveType::$t4)
                    ),*,

                    _ => Err(model_error)
                }
            }};
        }

        macro_rules! matrix_scalar {
            (
                $lhs:ident, $rhs:ident,
                ($($mat:ident),* $(,)?),
                ($($dmat:ident),* $(,)?)
            ) => {
                {
                    match ($lhs, $rhs) {
                        $(
                            (PrimitiveType::$mat, PrimitiveType::F32) => Some(PrimitiveType::$mat),
                            (PrimitiveType::$dmat, PrimitiveType::F64) => Some(PrimitiveType::$dmat),
                            (PrimitiveType::F32, PrimitiveType::$mat) => Some(PrimitiveType::$mat),
                            (PrimitiveType::F64, PrimitiveType::$dmat) => Some(PrimitiveType::$dmat),
                        )*
                        _ => None
                    }
                }
            };
        }

        match &expr.op {
            Operator::And | Operator::Or => require_exact!(lhs, rhs, (Bool, BVec2, BVec3, BVec4)),

            Operator::BitAnd | Operator::BitOr | Operator::BitXor => require_exact!(
                lhs,
                rhs,
                (Int, UInt, IVec2, UVec2, IVec3, UVec3, IVec4, UVec4)
            ),

            Operator::Greater | Operator::GreaterEq | Operator::Less | Operator::LessEq => {
                let (lhs, rhs) = casted!();
                require_exact!(lhs, rhs, (Int, UInt, F32, F64))
            }

            Operator::Plus | Operator::Minus | Operator::Div | Operator::Modulo => {
                let (lhs, rhs) = casted!();
                if matches!(op, Operator::Plus | Operator::Minus)
                    && lhs.is_matrix()
                    && rhs.is_matrix()
                {
                    // cool shortcut since they are both matrices
                    if lhs == rhs {
                        Ok((lhs.into(), ExprFlavour::Temp))
                    } else {
                        Err(model_error)
                    }
                } else if lhs.is_matrix() || rhs.is_matrix() {
                    if let Some(ty) = matrix_scalar!(
                        lhs,
                        rhs,
                        (
                            DMat2, DMat3, DMat4, DMat2x3, DMat2x4, DMat3x2, DMat3x4, DMat4x2,
                            DMat4x3
                        ),
                        (
                            Mat2, Mat3, Mat4, Mat2x3, Mat2x4, Mat3x2, Mat3x4, Mat4x2, Mat4x3
                        )
                    ) {
                        return Ok((ty.into(), ExprFlavour::Temp));
                    } else {
                        Err(model_error)
                    }
                } else {
                    let ty = multi_type_binop!(
                        lhs,
                        rhs,
                        (Int, UInt, F32, F64),
                        (IVec2, UVec2, Vec2, DVec2),
                        (IVec3, UVec3, Vec3, DVec3),
                        (IVec4, UVec4, Vec4, DVec4)
                    )?;

                    Ok((ty.into(), ExprFlavour::Temp))
                }
            }

            Operator::Mul => {
                let (lhs, rhs) = casted!();
                if lhs.is_matrix() || rhs.is_matrix() {
                    if lhs.is_primitive() {
                        if lhs == PrimitiveType::Bool {
                            return Err(model_error);
                        }
                        return Ok((rhs.into(), ExprFlavour::Temp));
                    } else if rhs.is_primitive() {
                        if rhs == PrimitiveType::Bool {
                            return Err(model_error);
                        }
                        return Ok((lhs.into(), ExprFlavour::Temp));
                    }

                    let (lhs_c, lhs_r) = if lhs.is_vector() {
                        (1, lhs.outer_dim())
                    } else {
                        (lhs.inner_dim(), lhs.outer_dim())
                    };

                    let (rhs_c, rhs_r) = if rhs.is_vector() {
                        (rhs.outer_dim(), 1)
                    } else {
                        (rhs.inner_dim(), rhs.outer_dim())
                    };

                    if lhs_r != rhs_c {
                        return Err(model_error);
                    }

                    let ty = if lhs.primitive_ty() == PrimitivePrimitiveType::F64
                        || rhs.primitive_ty() == PrimitivePrimitiveType::F64
                    {
                        PrimitivePrimitiveType::F64
                    } else {
                        PrimitivePrimitiveType::F32
                    };

                    Ok((
                        PrimitiveType::from_parts(ty, Some(lhs_c), Some(rhs_r)).into(),
                        ExprFlavour::Temp,
                    ))
                } else {
                    let ty = multi_type_binop!(
                        lhs,
                        rhs,
                        (Int, UInt, F32, F64),
                        (IVec2, UVec2, Vec2, DVec2),
                        (IVec3, UVec3, Vec3, DVec3),
                        (IVec4, UVec4, Vec4, DVec4)
                    )?;

                    Ok((ty.into(), ExprFlavour::Temp))
                }
            }

            Operator::Lsh | Operator::Rsh | Operator::LogicalRsh => shift!(
                (Int, UInt),
                (Int, UInt),
                (IVec2, UVec2, IVec3, UVec3, IVec4, UVec4),
                (
                    IVec2 => (IVec2, UVec2),
                    UVec2 => (IVec2, UVec2),
                    IVec3 => (IVec3, UVec3),
                    UVec3 => (IVec3, UVec3),
                    IVec4 => (IVec4, UVec4),
                    UVec4 => (IVec4, UVec4)
                )
            ),

            // basically im a retard and forgot these can take complex types so now i have to do them way above before i like filter out for primitives
            Operator::Merge | Operator::EqEq | Operator::Neq => unreachable!(),

            op => unreachable!("parser generated binop for {}", op),
        }
    }

    // the following 1k lines of code are held together by hopes and dreams and useless barely readable macros
    fn handle_builtin_fn(
        &mut self,
        expr: &mut Expr,
        scope: &SharedScope,
    ) -> parser::Result<(Type, ExprFlavour)> {
        // TODO: despite being moved to a different function, this code is still an utter mess and dogshit
        let Expr::BuiltinFnCall(b) = expr else {
            unreachable!()
        };

        let mut args = Vec::with_capacity(b.args.len());
        let mut components = Vec::with_capacity(b.args.len());

        let mut exterminate = false;

        for (mut arg, tkn) in b.args.drain(..) {
            let (ty, _) = self.handle_expr(&mut arg, scope)?;
            if matches!(ty, Type::Never) {
                exterminate = true;
                args.push((arg, tkn));
                break;
            }

            components.push((ty, arg.merge_and_full()));
            args.push((arg, tkn));
        }

        macro_rules! exterminate {
            () => {{
                if exterminate {
                    *expr = Expr::Block(BlockExpr {
                        open_tkn: TokCtx::empty(),
                        scope: scope.clone(),
                        stmts: args
                            .into_iter()
                            .map(|(expr, _)| {
                                Stmt::Expr(ExprStmt {
                                    expr,
                                    semi_tkn: TokCtx::empty(),
                                })
                            })
                            .collect(),
                        close_tkn: TokCtx::empty(),
                        ty: Some(Type::Never),
                    });
                    return Ok((Type::Never, ExprFlavour::Lit));
                }

                b.args = args;
            }};
        }

        macro_rules! check_arg_count {
            ($min:literal, $max:literal) => {{
                if args.len() < $min {
                    return Err(ParseErr {
                        ty: ParseErrType::IllegalParamCount(
                            "builtin function",
                            b.function.to_string(),
                            $min,
                            args.len(),
                        ),
                        ctx: b.close_tkn.clone(),
                        hint: Some("consider adding the missing parameters".to_string()),
                    });
                } else if args.len() > $max {
                    return Err(ParseErr {
                        ty: ParseErrType::IllegalParamCount(
                            "builtin function",
                            b.function.to_string(),
                            $max,
                            args.len(),
                        ),
                        ctx: args[$max].0.merge_and_full(),
                        hint: Some("consider removing trailing parameters".to_string()),
                    });
                }

                exterminate!();
            }};
            ($val:literal) => {
                check_arg_count!($val, $val)
            };
        }

        macro_rules! check_nth_param {
                    (
                        $n:literal,
                        $r:expr,
                        ($($bt:ident),*),
                        ($($pm:ident),*),
                        ($(($($ct:ident),*)),*)
                    ) => {{
                        let (component, token) = &(components[$n]);
                        match (component) {
                            Type::Builtin(r) => {
                                match r.ty {
                                    $(
                                        BuiltinType::$bt => {
                                            Ok(if let Some(r) = $r { r } else { BuiltinType::$bt.into() })
                                        },
                                    )*
                                    _ => {
                                        return Err(ParseErr {
                                            ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), $n, vec![$(BuiltinType::$bt.into(),)*], components[$n].0.clone()),
                                            ctx: token.clone(),
                                            hint: Some("consider changing the type of the parameter to be one of the listed".to_string()),
                                        })
                                    }
                                }
                            }
                            Type::Primitive(r) => {
                                match r.ty {
                                    $(
                                        PrimitiveType::$pm => {
                                            Ok(if let Some(r) = $r { r } else { PrimitiveType::$pm.into() })
                                        },
                                    )*
                                    $(
                                        $(
                                            PrimitiveType::$ct => {
                                                Ok(PrimitiveType::$pm.into())
                                            },
                                        )*
                                    )*
                                    _ => {
                                        return Err(ParseErr {
                                            ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), $n, vec![$(PrimitiveType::$pm.into(),)*], components[$n].0.clone()),
                                            ctx: token.clone(),
                                            hint: Some("consider changing the type of the parameter to be one of the listed".to_string()),
                                        })
                                    }
                                }
                            }
                            _ => {
                                return Err(ParseErr {
                                    ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), $n, vec![$(PrimitiveType::$pm.into(),)*], components[$n].0.clone()),
                                    ctx: token.clone(),
                                    hint: Some("consider changing the type of the parameter to be one of the listed".to_string()),
                                })
                            }
                        }
                    }}
                }

        // b.open_tkn.t
        macro_rules! fn_1p {
                    (
                        $r:expr,
                        ($($pm:ident),*),
                        ($(($($ct:ident),*)),*)
                    ) => {{
                        check_arg_count!(1);

                        let r = check_nth_param!(0, $r, (), ($($pm),*), ($(($($ct),*)),*))?;
                        r
                    }}
                }

        macro_rules! fn_1p_o {
                    (
                        $r:expr,
                        ($($pm:ident),*),
                        ($(($($ct:ident),*)),*),
                        ($($opm:ident),*)
                    ) => {{
                        check_arg_count!(1);

                        let r = check_nth_param!(0, $r, (), ($($pm),*), ($(($($ct),*)),*))?;

                        match &r {
                            Type::Primitive(t) => {
                                match t.ty {
                                    $(
                                        PrimitiveType::$pm => PrimitiveType::$opm.into(),
                                    )*
                                    _ => unsafe { unreachable_unchecked() },
                                }
                            },
                            _ => unsafe { unreachable_unchecked() }
                        }
                    }}
                }

        macro_rules! fn_1p_match_private_parts {
                    (
                        $r:expr,
                        ($($pm:ident),*),
                        ($(($($ct:ident),*)),*)
                    ) => {{
                        check_arg_count!(1);

                        let r = check_nth_param!(0, $r, (), ($($pm),*), ($(($($ct),*)),*))?;
                        if let Some(ro) = $r {
                            if let Type::Primitive(s) = ro && let Type::Primitive(s2) = r {
                                PrimitiveType::from_parts(s.ty.primitive_ty(), Some(s2.ty.outer_dim()), None).into()
                            } else { r }
                        } else { r }
                    }}
                }

        macro_rules! fn_2p {
                    (
                        $r:expr,
                        ($($pm1:ident),*),
                        ($($pm2:ident),*),
                        ($(($($ct:ident),*)),*)
                    ) => {{
                        check_arg_count!(2);

                        let p1 = check_nth_param!(0, $r, (), ($($pm1),*), ($(($($ct),*)),*))?;
                        let p2 = check_nth_param!(1, $r, (), ($($pm2),*), ($(($($ct),*)),*))?;

                        if p1 != p2 {
                            return Err(ParseErr {
                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1], components[1].0.clone()),
                                ctx: components[1].1.clone(),
                                hint: Some("consider changing the second parameter type to match the first".to_string()),
                            })
                        }

                        p1
                    }}
                }

        macro_rules! fn_2p_rvec {
                    (
                        $r:ident,
                        ($($pm1:ident),*),
                        ($($pm2:ident),*),
                        ($(($($ct:ident),*)),*)
                    ) => {{
                        check_arg_count!(2);

                        let p1 = check_nth_param!(0, None::<Type>, (), ($($pm1),*), ($(($($ct),*)),*))?;
                        let p2 = check_nth_param!(1, None::<Type>, (), ($($pm2),*), ($(($($ct),*)),*))?;

                        if p1 != p2 {
                            return Err(ParseErr {
                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1], components[1].0.clone()),
                                ctx: components[1].1.clone(),
                                hint: Some("consider changing the second parameter type to match the first".to_string()),
                            })
                        }

                        if let Type::Primitive(s2) = p1 {
                            PrimitiveType::from_parts(PrimitivePrimitiveType::$r, Some(s2.ty.outer_dim()), None).into()
                        } else { p1 }
                    }}
                }

        macro_rules! fn_3p {
                    (
                        $r:expr,
                        ($($pm1:ident),*),
                        ($($pm2:ident),*),
                        ($($pm3:ident),*),
                        ($(($($ct:ident),*)),*)
                    ) => {{
                        check_arg_count!(2);

                        let p1 = check_nth_param!(0, $r, (), ($($pm1),*), ($(($($ct),*)),*))?;
                        let p2 = check_nth_param!(1, $r, (), ($($pm2),*), ($(($($ct),*)),*))?;
                        let p3 = check_nth_param!(2, $r, (), ($($pm3),*), ($(($($ct),*)),*))?;

                        if p1 != p2 {
                            return Err(ParseErr {
                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1], components[1].0.clone()),
                                ctx: components[1].1.clone(),
                                hint: Some("consider changing the second parameter type to match the first".to_string()),
                            })
                        }

                        if p2 != p3 {
                            return Err(ParseErr {
                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 2, vec![p1], components[2].0.clone()),
                                ctx: components[2].1.clone(),
                                hint: Some("consider changing the third parameter type to match the first".to_string()),
                            })
                        }

                        p1
                    }}
                }

        macro_rules! fn_2p_2d {
                    (
                        $r:expr,
                        ($($pm1:ident),*),
                        ($($pm2:ident),*),
                        ($(($($ct:ident),*)),*),
                        ($($opm2:ident),*)
                    ) => {{
                        check_arg_count!(2);

                        let p1 = check_nth_param!(0, $r, (), ($($pm1),*), ($(($($ct),*)),*))?;
                        let p2 = check_nth_param!(1, $r, (), ($($pm2),*), ($(($($ct),*)),*))?;

                        if p1 != p2 {
                            match &p2 {
                                Type::Primitive(t) => {
                                    match t.ty {
                                        $(
                                            PrimitiveType::$opm2 => {},
                                        )*
                                        _ => {
                                            return Err(ParseErr {
                                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1, $(PrimitiveType::$opm2.into(),)*], components[1].0.clone()),
                                                ctx: components[1].1.clone(),
                                                hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                            })
                                        }
                                    }
                                },
                                _ => {
                                    return Err(ParseErr {
                                        ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1, $(PrimitiveType::$opm2.into(),)*], components[1].0.clone()),
                                        ctx: components[1].1.clone(),
                                        hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                    })
                                }
                            }
                        }

                        p1
                    }}
                }

        macro_rules! fn_2p_1d {
                    (
                        $r:expr,
                        ($($pm1:ident),*),
                        ($($pm2:ident),*),
                        ($(($($ct:ident),*)),*),
                        ($($opm1:ident),*)
                    ) => {{
                        check_arg_count!(2);

                        let p1 = check_nth_param!(0, $r, (), ($($pm1),*), ($(($($ct),*)),*))?;
                        let p2 = check_nth_param!(1, $r, (), ($($pm2),*), ($(($($ct),*)),*))?;

                        if p1 != p2 {
                            match &p2 {
                                Type::Primitive(t) => {
                                    match t.ty {
                                        $(
                                            PrimitiveType::$opm1 => {},
                                        )*
                                        _ => {
                                            return Err(ParseErr {
                                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1, $(PrimitiveType::$opm1.into(),)*], components[1].0.clone()),
                                                ctx: components[1].1.clone(),
                                                hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                            })
                                        }
                                    }
                                },
                                _ => {
                                    return Err(ParseErr {
                                        ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1, $(PrimitiveType::$opm1.into(),)*], components[1].0.clone()),
                                        ctx: components[1].1.clone(),
                                        hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                    })
                                }
                            }
                        }

                        p1
                    }}
                }

        macro_rules! fn_3p_23d {
                    (
                        $r:expr,
                        ($($pm1:ident),*),
                        ($($pm2:ident),*),
                        ($($pm3:ident),*),
                        ($(($($ct:ident),*)),*),
                        ($($opm23:ident),*)
                    ) => {{
                        check_arg_count!(3);

                        let p1 = check_nth_param!(0, $r, (), ($($pm1),*), ($(($($ct),*)),*))?;
                        let p2 = check_nth_param!(1, $r, (), ($($pm2),*), ($(($($ct),*)),*))?;
                        let p3 = check_nth_param!(2, $r, (), ($($pm3),*), ($(($($ct),*)),*))?;

                        if !(p1 == p2 && p2 == p3) {
                            match &p2 {
                                Type::Primitive(t) => {
                                    match t.ty {
                                        $(
                                            PrimitiveType::$opm23 => {},
                                        )*
                                        _ => {
                                            return Err(ParseErr {
                                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1, $(PrimitiveType::$opm23.into(),)*], components[2].0.clone()),
                                                ctx: components[1].1.clone(),
                                                hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                            })
                                        }
                                    }
                                },
                                _ => {
                                    return Err(ParseErr {
                                        ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1, $(PrimitiveType::$opm23.into(),)*], components[2].0.clone()),
                                        ctx: components[1].1.clone(),
                                        hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                    })
                                }
                            }

                            if p2 != p3 {
                                return Err(ParseErr {
                                    ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 2, vec![p1, $(PrimitiveType::$opm23.into(),)*], components[2].0.clone()),
                                    ctx: components[1].1.clone(),
                                    hint: Some("consider changing the second parameter type to match any of the listed and the second parameter".to_string()),
                                })
                            }
                        }

                        p1
                    }}
                }

        macro_rules! fn_3p_12d {
                    (
                        $r:expr,
                        ($($pm1:ident),*),
                        ($($pm2:ident),*),
                        ($($pm3:ident),*),
                        ($(($($ct:ident),*)),*),
                        ($($opm12:ident),*)
                    ) => {{
                        check_arg_count!(3);

                        let p1 = check_nth_param!(0, $r, (), ($($pm1),*), ($(($($ct),*)),*))?;
                        let p2 = check_nth_param!(1, $r, (), ($($pm2),*), ($(($($ct),*)),*))?;
                        let p3 = check_nth_param!(2, $r, (), ($($pm3),*), ($(($($ct),*)),*))?;

                        if !(p1 == p2 && p2 == p3) {
                            match &p1 {
                                Type::Primitive(t) => {
                                    match t.ty {
                                        $(
                                            PrimitiveType::$opm12 => {},
                                        )*
                                        _ => {
                                            return Err(ParseErr {
                                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 0, vec![p1, $(PrimitiveType::$opm12.into(),)*], components[2].0.clone()),
                                                ctx: components[1].1.clone(),
                                                hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                            })
                                        }
                                    }
                                },
                                _ => {
                                    return Err(ParseErr {
                                        ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 0, vec![p1, $(PrimitiveType::$opm12.into(),)*], components[2].0.clone()),
                                        ctx: components[1].1.clone(),
                                        hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                    })
                                }
                            }

                            if p1 != p2 {
                                return Err(ParseErr {
                                    ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1, $(PrimitiveType::$opm12.into(),)*], components[2].0.clone()),
                                    ctx: components[1].1.clone(),
                                    hint: Some("consider changing the second parameter type to match any of the listed and the first parameter".to_string()),
                                })
                            }
                        }

                        p1
                    }}
                }

        macro_rules! fn_3p_3d {
                    (
                        $r:expr,
                        ($($pm1:ident),*),
                        ($($pm2:ident),*),
                        ($($pm3:ident),*),
                        ($(($($ct:ident),*)),*),
                        ($($opm3:ident),*)
                    ) => {{
                        check_arg_count!(3);

                        let p1 = check_nth_param!(0, $r, (), ($($pm1),*), ($(($($ct),*)),*))?;
                        let p2 = check_nth_param!(1, $r, (), ($($pm2),*), ($(($($ct),*)),*))?;
                        let p3 = check_nth_param!(2, $r, (), ($($pm3),*), ($(($($ct),*)),*))?;

                        if p1 != p2 {
                           return Err(ParseErr {
                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1], components[1].0.clone()),
                                ctx: components[1].1.clone(),
                                hint: Some("consider changing the second parameter type to match the first".to_string()),
                            })
                        }

                        match &p3 {
                            Type::Primitive(t) => {
                                match t.ty {
                                    $(
                                        PrimitiveType::$opm3 => {},
                                    )*
                                    _ => {
                                        return Err(ParseErr {
                                            ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1, $(PrimitiveType::$opm3.into(),)*], components[2].0.clone()),
                                            ctx: components[1].1.clone(),
                                            hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                        })
                                    }
                                }
                            },
                            _ => {
                                return Err(ParseErr {
                                    ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 1, vec![p1, $(PrimitiveType::$opm3.into(),)*], components[2].0.clone()),
                                    ctx: components[1].1.clone(),
                                    hint: Some("consider changing the second parameter type to match any of the listed".to_string()),
                                })
                            }
                        }

                        if p2 != p3 {
                            return Err(ParseErr {
                                ty: ParseErrType::MismatchedBuiltinFnParam(b.function.to_string(), 2, vec![p1, $(PrimitiveType::$opm3.into(),)*], components[2].0.clone()),
                                ctx: components[1].1.clone(),
                                hint: Some("consider changing the second parameter type to match any of the listed and the second parameter".to_string()),
                            })
                        }

                        p1
                    }}
                }

        // floaty types
        macro_rules! gentype_1p_nr {
            () => {
                fn_1p!(
                    None::<Type>,
                    (F32, Vec2, Vec3, Vec4),
                    ((Int, UInt), (IVec2, UVec2), (IVec3, UVec3), (IVec4, UVec4))
                )
            };
        }

        macro_rules! genfdtype_1p_nr {
            () => {
                fn_1p!(
                    None::<Type>,
                    (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                    (
                        (Int, UInt),
                        (),
                        (IVec2, UVec2),
                        (),
                        (IVec3, UVec3),
                        (),
                        (IVec4, UVec4),
                        ()
                    )
                )
            };
        }

        macro_rules! genfditype_1p_nr {
            () => {
                fn_1p!(
                    None::<Type>,
                    (
                        F32, F64, Int, Vec2, DVec2, IVec2, Vec3, DVec3, IVec3, Vec4, DVec4, IVec4
                    ),
                    ((), (), (), (), (), (), (), (), (), (), (), ())
                )
            };
        }

        // additional check for doubly supported functions, if one f64 present -> upcast all to f64

        // floaty + doubly types (+ compiler feature check)

        macro_rules! gentype_2p_nr {
            () => {
                fn_2p!(
                    None::<Type>,
                    (F32, Vec2, Vec3, Vec4),
                    (F32, Vec2, Vec3, Vec4),
                    ((), (), (), ())
                )
            };
        }

        macro_rules! genfdtype_2p_nr {
            () => {
                fn_2p!(
                    None::<Type>,
                    (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                    (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                    ((), (), (), (), (), (), (), ())
                )
            };
        }

        macro_rules! constructor {
                    (@known $basetype:ident, $len:literal, $out:ident, $f:ident) => {{
                        check_arg_count!(1, $len);

                        let mut count = 0;

                        for (component, token) in components {
                            let Type::Primitive(component) = component else { unreachable!() };
                            let component = component.ty;

                            if component.$f().maybe_cast(PrimitiveType::$basetype) != PrimitiveType::$basetype {
                                return Err(ParseErr {
                                    ty: ParseErrType::MismatchedConstructorParam(b.function.to_string(), PrimitiveType::$basetype, component.$f()),
                                    ctx: token,
                                    hint: Some("consider changing the type of the parameter to be one of the listed".to_string()),
                                })
                            }

                            count += component.outer_dim();
                        }

                        if count != $len && count != 1 {
                            return Err(ParseErr {
                                ty: ParseErrType::BuiltinConstructorOverflow(b.function.to_string(), $len, count),
                                ctx: b.name_tkn.clone(),
                                hint: None,
                            })
                        }

                        PrimitiveType::$out.into()
                    }};
                    (base $ty:ident) => {{
                        check_arg_count!(1);

                        let (component, token) = components.pop().unwrap();

                        let Type::Primitive(component) = component else { unreachable!() };
                        let component = component.ty;

                        if component.is_castable(PrimitiveType::$ty) {
                            return Err(ParseErr {
                                ty: ParseErrType::MismatchedConstructorParamButStupider(b.function.to_string(), PrimitiveType::$ty, component),
                                ctx: token,
                                hint: Some("consider changing the type of the parameter".to_string()),
                            })
                        }

                        PrimitiveType::$ty.into()
                    }};
                    (vec $basetype:ident, $len:literal, $out:ident) => {
                        constructor!(@known $basetype, $len, $out, component_ty)
                    };
                    (mat $basetype:ident, $len:literal, $out:ident) => {
                        constructor!(@known $basetype, $len, $out, matrix_component_ty)
                    };
                }

        let ty = match b.function {
            BuiltinFn::F32 => constructor!(base F32),
            BuiltinFn::F64 => constructor!(base F64),
            BuiltinFn::Bool => constructor!(base Bool),
            BuiltinFn::Int => constructor!(base Int),
            BuiltinFn::Uint => constructor!(base UInt),

            BuiltinFn::Vec2 => constructor!(vec F32, 2, Vec2),
            BuiltinFn::Vec3 => constructor!(vec F32, 3, Vec3),
            BuiltinFn::Vec4 => constructor!(vec F32, 4, Vec4),

            BuiltinFn::DVec2 => constructor!(vec F64, 2, DVec2),
            BuiltinFn::DVec3 => constructor!(vec F64, 3, DVec3),
            BuiltinFn::DVec4 => constructor!(vec F64, 4, DVec4),

            BuiltinFn::IVec2 => constructor!(vec Int, 2, IVec2),
            BuiltinFn::IVec3 => constructor!(vec Int, 3, IVec3),
            BuiltinFn::IVec4 => constructor!(vec Int, 4, IVec4),

            BuiltinFn::UVec2 => constructor!(vec UInt, 2, UVec2),
            BuiltinFn::UVec3 => constructor!(vec UInt, 3, UVec3),
            BuiltinFn::UVec4 => constructor!(vec UInt, 4, UVec4),

            BuiltinFn::BVec2 => constructor!(vec Bool, 2, BVec2),
            BuiltinFn::BVec3 => constructor!(vec Bool, 3, BVec3),
            BuiltinFn::BVec4 => constructor!(vec Bool, 4, BVec4),

            BuiltinFn::Mat2 => constructor!(mat Vec2, 2, Mat2),
            BuiltinFn::Mat2x2 => constructor!(mat Vec2, 2, Mat2),
            BuiltinFn::Mat2x3 => constructor!(mat Vec2, 3, Mat2x3),
            BuiltinFn::Mat2x4 => constructor!(mat Vec2, 4, Mat2x4),

            BuiltinFn::Mat3 => constructor!(mat Vec3, 3, Mat3),
            BuiltinFn::Mat3x2 => constructor!(mat Vec3, 2, Mat3x2),
            BuiltinFn::Mat3x3 => constructor!(mat Vec3, 3, Mat3),
            BuiltinFn::Mat3x4 => constructor!(mat Vec3, 4, Mat3x4),

            BuiltinFn::Mat4 => constructor!(mat Vec4, 4, Mat4),
            BuiltinFn::Mat4x2 => constructor!(mat Vec4, 2, Mat4x2),
            BuiltinFn::Mat4x3 => constructor!(mat Vec4, 3, Mat4x3),
            BuiltinFn::Mat4x4 => constructor!(mat Vec4, 4, Mat4),

            BuiltinFn::DMat2 => constructor!(mat DVec2, 2, DMat2),
            BuiltinFn::DMat2x2 => constructor!(mat DVec2, 2, DMat2),
            BuiltinFn::DMat2x3 => constructor!(mat DVec2, 3, DMat2x3),
            BuiltinFn::DMat2x4 => constructor!(mat DVec2, 4, DMat2x4),

            BuiltinFn::DMat3 => constructor!(mat DVec3, 3, DMat3),
            BuiltinFn::DMat3x2 => constructor!(mat DVec3, 2, DMat3x2),
            BuiltinFn::DMat3x3 => constructor!(mat DVec3, 3, DMat3),
            BuiltinFn::DMat3x4 => constructor!(mat DVec3, 4, DMat3x4),

            BuiltinFn::DMat4 => constructor!(mat DVec4, 4, DMat4),
            BuiltinFn::DMat4x2 => constructor!(mat DVec4, 2, DMat4x2),
            BuiltinFn::DMat4x3 => constructor!(mat DVec4, 3, DMat4x3),
            BuiltinFn::DMat4x4 => constructor!(mat DVec4, 4, DMat4),

            BuiltinFn::Radians
            | BuiltinFn::Degrees
            | BuiltinFn::Sin
            | BuiltinFn::Cos
            | BuiltinFn::Tan
            | BuiltinFn::Asin
            | BuiltinFn::Acos
            | BuiltinFn::Atan
            | BuiltinFn::Sinh
            | BuiltinFn::Cosh
            | BuiltinFn::Tanh
            | BuiltinFn::Asinh
            | BuiltinFn::Acosh
            | BuiltinFn::Atanh
            | BuiltinFn::Atan2
            | BuiltinFn::Exp
            | BuiltinFn::Log
            | BuiltinFn::Exp2
            | BuiltinFn::Log2 => gentype_1p_nr!(),

            BuiltinFn::Sqrt
            | BuiltinFn::Inversesqrt
            | BuiltinFn::Floor
            | BuiltinFn::Trunc
            | BuiltinFn::Round
            | BuiltinFn::RoundEven
            | BuiltinFn::Ceil
            | BuiltinFn::Fract => genfdtype_1p_nr!(),

            BuiltinFn::Abs | BuiltinFn::Sign => genfditype_1p_nr!(),

            BuiltinFn::Pow => gentype_2p_nr!(),

            BuiltinFn::Mod => fn_2p_2d!(
                None::<Type>,
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (
                    (Int, UInt),
                    (),
                    (IVec2, UVec2),
                    (),
                    (IVec3, UVec3),
                    (),
                    (IVec4, UVec4),
                    ()
                ),
                (F32, F64)
            ),
            BuiltinFn::Modf => genfdtype_2p_nr!(),

            BuiltinFn::Min | BuiltinFn::Max => fn_2p_2d!(
                None::<Type>,
                (
                    F32, F64, Int, UInt, Vec2, DVec2, IVec2, UVec2, Vec3, DVec3, IVec3, UVec3,
                    Vec4, DVec4, IVec4, UVec4
                ),
                (
                    F32, F64, Int, UInt, Vec2, DVec2, IVec2, UVec2, Vec3, DVec3, IVec3, UVec3,
                    Vec4, DVec4, IVec4, UVec4
                ),
                (
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    ()
                ),
                (F32, F64, Int, UInt)
            ),

            BuiltinFn::Clamp => fn_3p_23d!(
                None::<Type>,
                (
                    F32, F64, Int, UInt, Vec2, DVec2, IVec2, UVec2, Vec3, DVec3, IVec3, UVec3,
                    Vec4, DVec4, IVec4, UVec4
                ),
                (
                    F32, F64, Int, UInt, Vec2, DVec2, IVec2, UVec2, Vec3, DVec3, IVec3, UVec3,
                    Vec4, DVec4, IVec4, UVec4
                ),
                (
                    F32, F64, Int, UInt, Vec2, DVec2, IVec2, UVec2, Vec3, DVec3, IVec3, UVec3,
                    Vec4, DVec4, IVec4, UVec4
                ),
                (
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    (),
                    ()
                ),
                (F32, F64, Int, UInt)
            ),

            BuiltinFn::Mix => fn_3p_3d!(
                None::<Type>, // Fuck you mix im not doing the stupid ass boolean overloads // hello im max, they are not even possible naymore since we implicitly cast ints to floats, who in their right fucking mind ever needs to do mix(true false true) like hmmm yes let me do that like what the fuck is going on in the retarded mind of whoever the hell wrote that code
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (
                    (Int, UInt),
                    (),
                    (IVec2, UVec2),
                    (),
                    (IVec3, UVec3),
                    (),
                    (IVec4, UVec4),
                    ()
                ),
                (F32, F64)
            ),

            BuiltinFn::Step => fn_2p_1d!(
                None::<Type>,
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (
                    (Int, UInt),
                    (),
                    (IVec2, UVec2),
                    (),
                    (IVec3, UVec3),
                    (),
                    (IVec4, UVec4),
                    ()
                ),
                (F32, F64)
            ),

            BuiltinFn::Smoothstep => fn_3p_12d!(
                None::<Type>,
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (
                    (Int, UInt),
                    (),
                    (IVec2, UVec2),
                    (),
                    (IVec3, UVec3),
                    (),
                    (IVec4, UVec4),
                    ()
                ),
                (F32, F64)
            ),

            BuiltinFn::Isnan | BuiltinFn::Isinf => fn_1p_match_private_parts!(
                Some(PrimitiveType::Bool.into()),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                ((), (), (), (), (), (), (), ())
            ),

            BuiltinFn::Length | BuiltinFn::Distance | BuiltinFn::Dot => {
                let r = fn_1p!(
                    None::<Type>,
                    (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                    ((), (), (), (), (), (), (), ())
                );

                if let Type::Primitive(s) = r {
                    PrimitiveType::from_parts(s.ty.primitive_ty(), Some(1), None).into()
                } else {
                    unreachable!(); // hopefully...
                }
            }

            BuiltinFn::Cross => fn_2p!(None::<Type>, (Vec3, DVec3), (Vec3, DVec3), ((), ())),

            BuiltinFn::Normalize => genfdtype_1p_nr!(),
            BuiltinFn::Faceforward => fn_3p!(
                None::<Type>,
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                ((), (), (), (), (), (), (), ())
            ),
            BuiltinFn::Reflect => fn_2p!(
                None::<Type>,
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                ((), (), (), (), (), (), (), ())
            ),
            BuiltinFn::Refract => fn_3p_3d!(
                None::<Type>,
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (F32, F64, Vec2, DVec2, Vec3, DVec3, Vec4, DVec4),
                (
                    (Int, UInt),
                    (),
                    (IVec2, UVec2),
                    (),
                    (IVec3, UVec3),
                    (),
                    (IVec4, UVec4),
                    ()
                ),
                (F32)
            ),

            BuiltinFn::FloatBitsToInt => fn_1p_o!(
                None::<Type>,
                (F32, Vec2, Vec3, Vec4),
                ((Int, UInt), (IVec2, UVec2), (IVec3, UVec3), (IVec4, UVec4)),
                (Int, IVec2, IVec3, IVec4)
            ),
            BuiltinFn::FloatBitsToUint => fn_1p_o!(
                None::<Type>,
                (F32, Vec2, Vec3, Vec4),
                ((Int, UInt), (IVec2, UVec2), (IVec3, UVec3), (IVec4, UVec4)),
                (UInt, UVec2, UVec3, UVec4)
            ),
            BuiltinFn::IntBitsToFloat => fn_1p_o!(
                None::<Type>,
                (Int, IVec2, IVec3, IVec4),
                ((), (), (), ()),
                (F32, Vec2, Vec3, Vec4)
            ),
            BuiltinFn::UintBitsToFloat => fn_1p_o!(
                None::<Type>,
                (UInt, UVec2, UVec3, UVec4),
                ((), (), (), ()),
                (F32, Vec2, Vec3, Vec4)
            ),

            BuiltinFn::Equal
            | BuiltinFn::NotEqual
            | BuiltinFn::GreaterThan
            | BuiltinFn::GreaterThanEqual
            | BuiltinFn::LessThan
            | BuiltinFn::LessThanEqual => fn_2p_rvec!(
                Bool,
                (Vec2, IVec2, UVec2, Vec3, IVec3, UVec3, Vec4, IVec4, UVec4),
                (Vec2, IVec2, UVec2, Vec3, IVec3, UVec3, Vec4, IVec4, UVec4),
                ((), (), (), (), (), (), (), (), ())
            ),

            BuiltinFn::All | BuiltinFn::Any | BuiltinFn::Not => fn_1p!(
                Some(PrimitiveType::Bool.into()),
                (BVec2, BVec3, BVec4),
                ((), (), ())
            ),

            // TODO: at least get like texture2d() and a few of the common fns to not be unstable
            _ => {
                // discord dead // lmao
                if self
                    .compiler
                    .options
                    .features
                    .force_unsupported_functions
                    .state(false)
                {
                    return Ok((Type::Unknown, ExprFlavour::Temp));
                } else {
                    return Err(ParseErr {
                        ty: ParseErrType::CompilerVersionAlpha,
                        ctx: b.name_tkn.clone(),
                        hint: Some("wait for max to do more stuff ig".to_string()),
                    });
                }
            }
        };

        b.ty = Some(ty.clone());
        Ok((ty, ExprFlavour::Temp))
    }
}
