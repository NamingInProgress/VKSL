use mvutils::utils::TetrahedronOp;
use crate::parser::ast::PrimitiveType;
use crate::parser::err::{ParseErr, ParseErrType};
use crate::scope::{SharedScope, SymbolId};
use crate::scope::ast::{Ast, Literal};
use crate::scope::ast::expr::{BinExpr, Expr, LitExpr, UnaryExpr};
use crate::scope::ast::stmt::{ExprStmt, MethodDeclStmt, Stmt};
use crate::scope::ast::ty::Type;
use crate::token::{Operator, TokCtx};
use crate::{parser, symbol};
use crate::compiler::VkslCompiler;

// I'm not an interface, but I Resolve Types!
pub struct ITypeResolver<'compiler> {
    compiler: &'compiler mut VkslCompiler,

    expected_returns: Vec<Type>,
    returned: bool,
    yieldable: bool,
    yielded: bool,
    yield_ty: Option<Type>,
    this_allowed: bool,
    this_types: Vec<SymbolId>,
    in_loop: bool,
    loop_interrputed: bool,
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
                return Ok($ty)
            }
        }

        Err(ParseErr {
            ty: ParseErrType::InvalidUnaryOperatorType($ty),
            ctx: $ctx,
            hint: Some($hint.to_string()),
        })
    }}
}

impl<'compiler> ITypeResolver<'compiler> {
    pub fn new(compiler: &'compiler mut VkslCompiler) -> Self {
        ITypeResolver {
            compiler,

            expected_returns: vec![],
            returned: false,
            yieldable: false,
            yielded: false,
            yield_ty: None,
            this_allowed: false,
            this_types: vec![],
            in_loop: false,
            loop_interrputed: false,
        }
    }

    pub fn resolve_types(&mut self, ast: &mut Ast, scope: &SharedScope) -> parser::Result<()> {
        // TODO: figure out whether function recusion check happens after simple always on optimizations? (maybe we dont have them in which case we build the static call graph here)
        for stmt in ast {
            self.handle_stmt(stmt, scope)?;
        }
        Ok(())
    }


    fn handle_stmt(&mut self, stmt: &mut Stmt, scope: &SharedScope) -> parser::Result<()> {
        macro_rules! opt_stmt {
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
                    let $name = self.handle_expr(expr, $scope)?;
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
                    let $name = self.handle_expr(expr, scope)?;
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
                            ctx: r.return_tkn.clone(),
                            hint: None,
                        });
                    }

                    let ty = self.handle_expr(expr, scope)?;

                    if ty != expected {
                        return Err(ParseErr {
                            ty: ParseErrType::MismatchedReturnTypes(expected, ty),
                            ctx: r.return_tkn.clone(),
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

                let ty = self.handle_expr(&mut y.expr, scope)?;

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
                let ty = self.handle_expr(&mut i.cond, scope)?;

                ensure_cond!(ty, TokCtx::merge(i.l_paren.clone(), i.r_paren.clone()), i.cond.clone(), i.r_paren.clone());

                debug_assert!(!self.yielded); // i cannot imagine this being false
                debug_assert!(!self.returned);
                debug_assert!(!self.loop_interrputed);

                self.handle_stmt(&mut i.branch, scope)?;

                // unless the retard known as myself fucks this up later these should never be both true
                debug_assert!(!self.returned || !self.yielded);
                let true_yielded = self.yielded;
                let true_returned = self.returned;
                let true_loopi = self.loop_interrputed;
                self.yielded = false;
                self.returned = false;
                self.loop_interrputed = false;

                opt_stmt!(i.else_branch, {
                    debug_assert!(!self.returned || !self.yielded);
                    self.yielded = (true_yielded || true_returned) && (self.yielded || self.returned) && (self.yielded || true_yielded);
                    self.loop_interrputed = (true_loopi || true_returned) && (self.loop_interrputed || self.returned) && (self.loop_interrputed || true_loopi);
                    self.returned &= true_returned;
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

                opt_expr!(f.after_run, &f.scope);

                self.yielded = false;
                self.returned = false;
                self.loop_interrputed = false;

                let prev_loop = self.in_loop;
                self.in_loop = true;

                self.handle_stmt(&mut f.block, &f.scope)?;
                debug_assert!(!self.returned || !self.yielded);

                if f.cond.is_some() {
                    self.returned = false;
                    self.yielded = false;
                }

                self.loop_interrputed = false;
                self.in_loop = prev_loop;
            }
            Stmt::While(w) => {
                let ty = self.handle_expr(&mut w.cond, scope)?;

                ensure_cond!(ty, TokCtx::merge(w.l_paren.clone(), w.r_paren.clone()), w.cond.clone(), w.r_paren.clone());

                debug_assert!(!self.yielded);
                debug_assert!(!self.returned);
                debug_assert!(!self.loop_interrputed);

                let prev_loop = self.in_loop;
                self.in_loop = true;

                self.handle_stmt(&mut w.block, scope)?;
                debug_assert!(!self.returned || !self.yielded);

                // idk i dont think we can guarantee at least 1 run of the loop as of this level of ast
                self.returned = false;
                self.yielded = false;

                self.loop_interrputed = false;
                self.in_loop = prev_loop;
            }
            Stmt::MethodDecl(s) => {
                let prev_this = self.this_allowed;
                self.this_allowed = false;
                self.handle_method_decl(s, scope)?;
                self.this_allowed = prev_this;
            },
            Stmt::VarDecl(v) => {
                symbol!((scope => v.symbol) as mut Variable, sym => {
                    opt_expr!(sym.init; ty => {
                        if matches!(ty, Type::Never) {
                            *stmt = Stmt::Expr(ExprStmt {
                                expr: sym.init.take().unwrap(),
                                semi_tkn: sym.semi_tkn.clone(),
                            });
                            // ok like we should NEVER access this but im paranoid
                            sym.ty = Some(Type::Never);
                            return Ok(());
                        } else if let Some(expected) = sym.ty.as_ref() {
                            if &ty != expected {
                                return Err(ParseErr {
                                    ty: ParseErrType::MismatchedTypes(sym.name.val.clone(), expected.clone(), ty.clone()),
                                    ctx: sym.eq_tkn.clone().unwrap(),
                                    hint: Some(format!("consider changing type of the variable: `let {}: {} {};`", sym.name.val, ty, TokCtx::merge(sym.eq_tkn.clone().unwrap(), sym.semi_tkn.clone()))),
                                });
                            }
                        } else {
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
                        let ty = self.handle_expr(ty, scope)?;
                        if matches!(ty, Type::Never) {
                            return Err(ParseErr {
                                ty: ParseErrType::ModificationInConst,
                                ctx: sym.eq_tkn.clone().unwrap(),
                                hint: None,
                            });
                        }

                        let expected = sym.ty.as_ref().unwrap();
                        if &ty != expected {
                            return Err(ParseErr {
                                ty: ParseErrType::MismatchedTypes(sym.name.val.clone(), expected.clone(), ty.clone()),
                                ctx: sym.eq_tkn.clone().unwrap(),
                                hint: Some(format!("consider changing type of the variable: `let {}: {} {};`", sym.name.val, ty, TokCtx::merge(sym.eq_tkn.clone().unwrap(), sym.semi_tkn.clone()))),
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
                        hint: Some("consider removing the erroneous `continue` statement".to_string()),
                    });
                }
                self.loop_interrputed = true;
            }

            // skipped yay! (actually not i have to do typechecks)
            // TODO: check types are valid for spriv
            Stmt::Extension(_) => {}
            Stmt::Input(_) => {}
            Stmt::Output(_) => {}
            Stmt::Provide(_) => {}
            Stmt::PushConstants(_) => {}
            Stmt::Uniform(_) => {}

            Stmt::Struct(s) => {
                let prev_this = self.this_allowed;
                self.this_allowed = true;
                self.this_types.push(s.symbol);
                for method in &mut s.methods {
                    self.handle_method_decl(method, &s.scope)?;
                }
                self.this_allowed = prev_this;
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

    fn handle_method_decl(&mut self, method: &mut MethodDeclStmt, scope: &SharedScope) -> parser::Result<()> {
        let (ty, ctx) = symbol!((scope => method.symbol) as Function, sym => {
            (sym.return_type.clone(), sym.fn_tkn.clone())
        });

        let prev_yieldable = self.yieldable;
        let prev_yield = self.yield_ty.take();
        let prev_yielded = self.yielded;
        let prev_returned = self.returned;
        let prev_this = self.this_allowed;
        let prev_loopi = self.loop_interrputed;
        let prev_loop = self.in_loop;
        self.yieldable = false;
        self.yielded = false;
        self.returned = false;
        self.this_allowed = false;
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
            })
        }

        self.yieldable = prev_yieldable;
        self.yielded = prev_yielded;
        self.returned = prev_returned;
        self.yield_ty = prev_yield;
        self.this_allowed = prev_this;
        self.loop_interrputed = prev_loopi;
        self.in_loop = prev_loop;

        Ok(())
    }

    fn handle_expr(&mut self, expr: &mut Expr, scope: &SharedScope) -> parser::Result<Type> {
        match expr {
            Expr::Unary(a) => self.handle_un_op(a, scope),
            // Expr::Binary(b) => self.handle_bin_op(b, scope),
            // Expr::FnCall(_) => {}
            // Expr::BuiltinFnCall(_) => {
            //     // oh no
            // }
            // Expr::Access(_) => {}
            // Expr::Variable(_) => {}
            Expr::Literal(l) => {
                l.ty = Some(l.lit.ty());
                Ok(l.lit.ty())
            }
            // Expr::Index(_) => {}
            // Expr::Ternary(_) => {}
            // Expr::PreFix(_) => {}
            // Expr::PostFix(_) => {}
            // Expr::Tuple(_) => {}
            // Expr::Array(_) => {}
            // Expr::Assign(_) => {}
            // Expr::Nonuniform(_) => {}
            // Expr::TupleAccess(_) => {}
            // Expr::AccessFnCall(_) => {}
            // Expr::This(_) => {}
            // Expr::As(_) => {}
            // Expr::Construct(_) => {}
            // Expr::Constructor(_) => {}
            Expr::Block(b) => {
                if (self.returned || self.loop_interrputed) {
                    return Ok(Type::Never);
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

                Ok(ty)
            }
            Expr::If(i) => {
                if self.returned || self.loop_interrputed {
                    return Ok(Type::Never);
                }

                let ty = self.handle_expr(&mut i.cond, scope)?;

                if matches!(ty, Type::Never) {
                    *expr = *i.cond.clone();
                    return Ok(Type::Never);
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

                self.handle_stmt(&mut i.branch, scope)?;

                debug_assert!(!self.returned || !self.yielded);
                let true_yielded = self.yielded;
                let true_returned = self.returned;
                let true_loopi = self.loop_interrputed;
                self.yielded = false;
                self.returned = false;
                self.loop_interrputed = false;

                self.handle_stmt(&mut i.else_branch, scope)?;
                debug_assert!(!self.returned || !self.yielded);
                let else_yielded = self.yielded;
                self.yielded = (true_yielded || true_returned) && (self.yielded || self.returned) && (self.yielded || true_yielded);
                self.loop_interrputed = (true_loopi || true_returned) && (self.loop_interrputed || self.returned) && (self.loop_interrputed || true_loopi);
                self.returned &= true_returned;

                if !self.yielded && (true_yielded | else_yielded) {
                    if self.yield_ty.as_ref().unwrap() != &Type::Void {
                        return Err(ParseErr {
                            ty: ParseErrType::IfBranchReturnMismatch,
                            hint: Some("consider adding a `yield` statement to both branches".to_string()),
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

                Ok(ty)
            }
            _ => todo!()
        }
    }

    #[allow(unused)]
    fn handle_un_op(&mut self, expr: &mut UnaryExpr, scope: &SharedScope) -> parser::Result<Type> {
        let ty = self.handle_expr(&mut expr.expr, scope)?;
        expr.ty = Some(ty.clone());
        if matches!(ty, Type::Never) {
            return Ok(Type::Never);
        }

        match &expr.op {
            Operator::Minus => {
                check_primitives!(ty, expr.op_tkn.clone(), "Try negating a type such as f32, ivec4, dmat4x2",
                    (Int, F32, F64, Vec2, IVec2, DVec2, Vec3, IVec3,DVec3, Vec4, IVec4, DVec4, Mat2,
                    Mat3, Mat4, Mat2x3, Mat2x4, Mat3x2, Mat3x4, Mat4x2, Mat4x3, DMat2, DMat3, DMat4, DMat2x3, DMat2x4, DMat3x2,
                    DMat3x4, DMat4x2, DMat4x2))
            }
            Operator::BitNegate => {
                check_primitives!(ty, expr.op_tkn.clone(), "Try negating a type such as int, uvec4, ivec3",
                    (Int, UInt, IVec2, UVec2, IVec3, UVec3, IVec4, UVec4))
            }
            Operator::Not => {
                check_primitives!(ty, expr.op_tkn.clone(), "Try negating a type such as bool, bvec3, bvec4", (Bool, BVec2, BVec3, BVec4))
            }
            op => unreachable!("parser generated unary expr with illegal operator '{}'", op)
        }
    }

    // fn handle_bin_op(&mut self, expr: &mut BinExpr, scope: &SharedScope) -> parser::Result<Type> {
    //     let lhs_ty = self.handle_expr(&mut expr.lhs, scope)?;
    //     if matches!(lhs_ty, Type::Never) {
    //         expr.ty = Some(lhs_ty);
    //         return Ok(Type::Never);
    //     }
    //     let rhs_ty = self.handle_expr(&mut expr.rhs, scope)?;
    //     if matches!(rhs_ty, Type::Never) {
    //         expr.ty = Some(rhs_ty);
    //         return Ok(Type::Never);
    //     }
    //     // TODO: fix this because like what if you have f32 == i32, thats valid and the type should be bool lmao
    //     expr.ty = Some(lhs_ty.clone());
    //
    //     macro_rules! check_primitives_both_eq {
    //         (
    //             $lhs_ty:ident,
    //             $rhs_ty:ident,
    //             $ctx:expr,
    //             $inner_hint:literal,
    //             $hint:literal,
    //             ($($t:ident),*)
    //         ) => {{
    //             let l = check_primitives!(lhs_ty, expr.op_tkn.clone(), "Try using a boolean type", (Bool, BVec2, BVec3, BVec4))?;
    //             let r = check_primitives!(rhs_ty, expr.op_tkn.clone(), "Try using a boolean type", (Bool, BVec2, BVec3, BVec4))?;
    //
    //             if l != r {
    //                 return Err(ParseErr {
    //                     ty: ParseErrType::InvalidBinaryOperationForTypes(l, r, expr.op),
    //                     ctx: expr.op_tkn.clone(),
    //                     hint: Some("Try replacing one with the correct type".to_string())
    //                 })
    //             }
    //         }};
    //     }
    //
    //     match &expr.op {
    //         Operator::And | Operator::Or => {
    //             check_primitives_both_eq!(lhs_ty, rhs_ty, expr.op_tkn.clone(), "Try using a boolean type", "Try replacing one with a boolean type",
    //                 (Bool, BVec2, BVec3, BVec4))
    //         }
    //
    //         Operator::BitAnd | Operator::BitOr | Operator::BitXor => {
    //             check_primitives_both_eq!(lhs_ty, rhs_ty, expr.op_tkn.clone(), "Try using an int or uint type", "Try replacing one with a int or uint type",
    //                 (IntLit, UIntLit, IVec2, UVec2, IVec3, UVec3, IVec4, UVec4))
    //         }
    //
    //         Operator::Plus => {}
    //         Operator::Minus => {}
    //         Operator::Mul => {}
    //         Operator::Div => {}
    //         Operator::Modulo => {}
    //
    //         Operator::Greater | Operator::GreaterEq | Operator::Less | Operator::LessEq => {
    //             check_primitives_both_eq!(lhs_ty, rhs_ty, expr.op_tkn.clone(), "Try using an int, uint, f32 or f64 type", "Try replacing one with a int, uint, f32 or f64 type",
    //                 (IntLit, UIntLit, FloatLit, DoubleLit))
    //         }
    //
    //         op if matches!(op, Operator::EqEq | Operator::Neq) => {
    //             if let Type::Primitive(a) = lhs_ty {
    //
    //             }
    //             let lit = if lhs.lit.primitive_ty().is_some() {
    //                 let (lhs, rhs) = Literal::try_cast(lhs.lit, rhs.lit).map_err(|t| ParseErr {
    //                     ty: t,
    //                     hint: Some("Try using types that can be implicitly cast".to_string()),
    //                     ctx: ctx.clone()
    //                 })?;
    //                 lhs == rhs
    //             } else {
    //                 lhs.lit == rhs.lit
    //             };
    //
    //             // lets gooo tetrahedron operator ftw
    //             let lit = Literal::BoolLit((op == Operator::EqEq).yn(lit, !lit));
    //
    //             Ok(LitExpr {
    //                 ty: Some(lit.ty()),
    //                 lit,
    //                 lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
    //             })
    //         }
    //
    //         Operator::Lsh => {}
    //         Operator::Rsh => {}
    //         Operator::LogicalRsh => {}
    //
    //         Operator::Merge => {}
    //
    //         op => unreachable!("parser generated binop for {}", op),
    //     }
    //
    //     todo!();
    // }
}
