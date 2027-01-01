use crate::compiler::VkslCompiler;
use crate::parser::err::{ParseErr, ParseErrType};
use crate::scope::ast::expr::Expr;
use crate::scope::ast::stmt::Stmt;
use crate::scope::ast::{Ast, Ident};
use crate::scope::{FnParamFlavour, SharedScope, SymbolId};
use crate::token::TokCtx;
use crate::{parser, symbol};
use mvutils::hashers::U64IdentityHasher;
use std::collections::{HashMap, HashSet};
use crate::parser::ast::UniformType;
use crate::parser::mods::Modifier;

// this is a horrible name even if we ignore the british spelling (it used to be ExprFlavour2)
// and now it's even more horrible
#[derive(Clone, PartialEq)]
pub enum ExprFnParamOriginFlavour {
    NotParam,
    In(SymbolId),
    Out(SymbolId, TokCtx),
    InOut(SymbolId),
    Uniform(SymbolId, TokCtx),
    PushConstant(TokCtx),
    Input(TokCtx),
    Provide(TokCtx),
    Output(TokCtx),
    This,
}

pub type CallMap = HashMap<SymbolId, Vec<SymbolId>, U64IdentityHasher>;

pub struct WalkerRunner<'compiler> {
    pub compiler: &'compiler mut VkslCompiler,
    
    pub calls: CallMap,
    pub called_by: CallMap,
    pub function_stack: Vec<SymbolId>,
    
    pub second_pass: bool,
}

impl<'compiler> WalkerRunner<'compiler> {
    pub fn new(compiler: &'compiler mut VkslCompiler) -> Self {
        WalkerRunner {
            compiler,
            calls: HashMap::with_hasher(U64IdentityHasher::default()),
            called_by: HashMap::with_hasher(U64IdentityHasher::default()),
            function_stack: vec![],
            
            second_pass: false,
        }
    } 
    
    pub fn handle(mut self, ast: &mut Ast, scope: &SharedScope) -> parser::Result<CallMap> {
        for stmt in ast.iter_mut() {
            self.handle_stmt(stmt, scope)?;
        }
        
        self.second_pass = true;
        for stmt in ast {
            self.handle_stmt(stmt, scope)?;
        }
        
        Ok(self.calls)
    }

    fn get_top_fn_for_handles(&mut self, ctx: TokCtx) -> parser::Result<SymbolId> {
        if let Some(f) = self.function_stack.last() {
            Ok(*f)
        } else {
            Err(ParseErr {
                ty: ParseErrType::CannotAccessThisHere,
                ctx,
                hint: Some("you cannot use shader inputs or outputs in global statements".to_string()),
            })
        }
    }

    fn handle_for_read(&mut self, flavour: ExprFnParamOriginFlavour, scope: &SharedScope) -> parser::Result<()> {
        macro_rules! access {
            ($ctx:ident, $id:ident) => {
                {
                    let f = self.get_top_fn_for_handles($ctx)?;

                    symbol!((scope => f) as mut Function, sym => {
                        sym.accesses.$id = true;
                    });

                    Ok(())
                }
            };
        }
        match flavour {
            ExprFnParamOriginFlavour::Out(id, ctx) => {
                symbol!((scope => id) as FnParam, sym => {
                    if !sym.was_assigned {
                        Err(ParseErr {
                            ty: ParseErrType::MaybeUninit(ctx.to_string()),
                            ctx,
                            hint: Some("a function param marked as an output must be written to before it is read".to_string()),
                        })
                    } else {
                        Ok(())
                    }
                })
            }
            ExprFnParamOriginFlavour::Provide(ctx) => access!(ctx, provide_r),
            ExprFnParamOriginFlavour::Uniform(_, ctx) => access!(ctx, uniform),
            ExprFnParamOriginFlavour::PushConstant(ctx) => access!(ctx, push_constant),
            ExprFnParamOriginFlavour::Input(ctx) => access!(ctx, input),
            ExprFnParamOriginFlavour::Output(ctx) => access!(ctx, output),
            _ => Ok(())
        }
    }

    fn handle_for_write(&mut self, flavour: ExprFnParamOriginFlavour, scope: &SharedScope) -> parser::Result<()> {
        macro_rules! access {
            ($ctx:ident, $id:ident) => {
                {
                    let f = self.get_top_fn_for_handles($ctx)?;

                    symbol!((scope => f) as mut Function, sym => {
                        sym.accesses.$id = true;
                    });

                    Ok(())
                }
            };
        }
        match flavour {
            ExprFnParamOriginFlavour::Out(id, _) => {
                symbol!((scope => id) as mut FnParam, sym => {
                    sym.was_assigned = true;
                });
                Ok(())
            }
            ExprFnParamOriginFlavour::In(id) => {
                symbol!((scope => id) as mut FnParam, sym => {
                    sym.flavour = FnParamFlavour::InOut;
                });
                Ok(())
            }
            ExprFnParamOriginFlavour::This => {
                if let Some(f) = self.function_stack.last() {
                    symbol!((scope => *f) as mut Function, sym => {
                        sym.writes_this = true;
                    });
                } else {
                    panic!("GASP ALARM! somehow we have a this outside a function that wasn't caught!")
                }
                Ok(())
            }
            ExprFnParamOriginFlavour::Provide(ctx) => access!(ctx, provide_w),
            ExprFnParamOriginFlavour::Output(ctx) => access!(ctx, output),
            ExprFnParamOriginFlavour::Input(ctx) | ExprFnParamOriginFlavour::PushConstant(ctx) => {
                Err(ParseErr {
                    ty: ParseErrType::NotAllowed,
                    ctx,
                    hint: Some("i think it should be fucking obvious you cant modify these".to_string()),
                })
            }
            ExprFnParamOriginFlavour::Uniform(sym, ctx) => {
                if symbol!((scope => sym) as Uniform, sym => {
                    sym.uniform_type == UniformType::SSBO && sym.mods.test("access") != Some(Modifier::Readonly)
                }) {
                    access!(ctx, uniform)
                } else {
                    Err(ParseErr {
                        ty: ParseErrType::NotMutable(ctx.to_string()),
                        ctx,
                        hint: Some("you may only modify SSBOs marked with the `writeonly` modifier".to_string()),
                    })
                }
            }
            _ => Ok(()),
        }
    }

    fn handle_stmt(&mut self, stmt: &mut Stmt, scope: &SharedScope) -> parser::Result<()> {
        macro_rules! read {
            ($expr:expr, $scope:expr) => {
                let expr = self.handle_expr($expr, $scope)?;
                self.handle_for_read(expr, $scope)?;
            };
            ($expr:expr) => {
                read!($expr, scope)
            }
        }

        match stmt {
            Stmt::If(i) => {
                read!(&mut i.cond);
                self.handle_stmt(i.branch.as_mut(), scope)?;
                if let Some(ref mut else_branch) = i.else_branch {
                    self.handle_stmt(else_branch.as_mut(), scope)?;
                }
            }
            Stmt::For(f) => {
                if let Some(ref mut expr) = f.start_cond {
                    self.handle_expr(expr, &f.scope)?;
                }
                if let Some(ref mut expr) = f.cond {
                    read!(expr, &f.scope);
                }
                if let Some(ref mut expr) = f.after_run {
                    self.handle_expr(expr, &f.scope)?;
                }
                self.handle_stmt(&mut f.block, &f.scope)?;
            },
            Stmt::While(w) => {
                read!(&mut w.cond);
                self.handle_stmt(&mut w.block, scope)?;
            },
            Stmt::MethodDecl(m) => {
                self.function_stack.push(m.symbol);
                
                if !self.second_pass {
                    symbol!((scope => m.symbol) as Function, sym => {
                        for param in &sym.params {
                            symbol!((scope => *param) as mut FnParam, sym => {
                                sym.was_assigned = false;
                            });
                        }
                    });
                }
                
                self.handle_stmt(&mut m.block, &m.scope)?;
                self.function_stack.pop();
            },
            Stmt::VarDecl(v) => {
                symbol!((scope => v.symbol) as mut Variable, sym => {
                    if let Some(ref mut init) = sym.init {
                        read!(init);
                    }
                });
            },
            Stmt::ConstDecl(c) => {
                symbol!((scope => c.symbol) as mut Variable, sym => {
                    if sym.constant.is_none() {
                        if let Some(ref mut init) = sym.init {
                            read!(init);
                        }
                    }
                });
            },
            Stmt::Return(r) => {
                if let Some(ref mut expr) = r.expr {
                    read!(expr);
                }
            },
            Stmt::Yield(y) => {
                read!(&mut y.expr);
            },
            Stmt::Struct(s) => {
                for m in &mut s.methods {
                    self.function_stack.push(m.symbol);

                    if !self.second_pass {
                        symbol!((scope => m.symbol) as Function, sym => {
                        for param in &sym.params {
                            symbol!((scope => *param) as mut FnParam, sym => {
                                sym.was_assigned = false;
                            });
                        }
                    });
                    }
                    
                    self.handle_stmt(&mut m.block, &m.scope)?;
                    self.function_stack.pop();
                }
            },
            Stmt::Block(b) => { 
                for s in &mut b.stmts {
                    self.handle_stmt(s, &b.scope)?;
                }
            },
            Stmt::Compound(c) => {
                for s in &mut c.components {
                    self.handle_stmt(s, scope)?;
                }
            },
            Stmt::Expr(e) => {
                self.handle_expr(&mut e.expr, scope)?;
            },
            Stmt::Semi(_) => {
                // But what if theres a semi
            },
            _ => {}
        };
        
        Ok(())
    }
    
    fn handle_expr(&mut self, expr: &mut Expr, scope: &SharedScope) -> parser::Result<ExprFnParamOriginFlavour> {
        if self.second_pass {
            self.handle_expr_2(expr, scope)
        } else {
            self.handle_expr_1(expr, scope)
        }
    }

    fn handle_expr_2(&mut self, expr: &mut Expr, scope: &SharedScope) -> parser::Result<ExprFnParamOriginFlavour> { 
        match expr {
            Expr::FnCall(f) => {
                symbol!((scope => f.ident.symbol) as Function, sym => {
                   for (i, (expr, _)) in f.args.iter_mut().enumerate() {
                        let expr = self.handle_expr_2(expr, scope)?;
                        
                        symbol!((scope => sym.params[i]) as FnParam, sym => {
                            if sym.flavour.is_read() {
                                self.handle_for_read(expr.clone(), scope)?;
                            }
                            if sym.flavour.is_write() {
                                self.handle_for_write(expr, scope)?;
                            }
                        })
                    } 
                });

                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::AccessFnCall(a) => {
                let expr = self.handle_expr_2(&mut a.parent, scope)?;
                self.handle_for_read(expr.clone(), scope)?;
                
                symbol!((scope => a.ident.symbol) as Function, sym => {
                    if sym.writes_this {
                        self.handle_for_write(expr, scope)?;
                    }
                    for (i, (expr, _)) in a.args.iter_mut().enumerate() {
                        let expr = self.handle_expr_2(expr, scope)?;
                            
                        symbol!((scope => sym.params[i]) as FnParam, sym => {
                            if sym.flavour.is_read() {
                                self.handle_for_read(expr.clone(), scope)?;
                            }
                            if sym.flavour.is_write() {
                                self.handle_for_write(expr, scope)?;
                            }
                        })
                    } 
                });

                Ok(ExprFnParamOriginFlavour::NotParam)
            },

            Expr::Access(a) => self.handle_expr_2(&mut a.parent, scope),
            Expr::Variable(v) => {
                if let Some(r) = symbol!((scope => v.ident.symbol) try as FnParam, sym => {
                    match sym.flavour {
                        FnParamFlavour::In => ExprFnParamOriginFlavour::In(sym.id),
                        FnParamFlavour::Out => ExprFnParamOriginFlavour::Out(sym.id, v.ident.tkn.clone()),
                        FnParamFlavour::InOut => ExprFnParamOriginFlavour::InOut(sym.id),
                    }
                }) {
                    return Ok(r);
                }

                macro_rules! io_symbol {
                    ($ty:ident) => {
                        if let Some(res) = symbol!((scope => v.ident.symbol) try as $ty, _sym => {
                            Ok(ExprFnParamOriginFlavour::$ty(v.ident.tkn.clone()))
                        }) {
                            return res;
                        }
                    };
                }
                
                if let Some(res) = symbol!((scope => v.ident.symbol) try as Uniform, _sym => {
                    Ok(ExprFnParamOriginFlavour::Uniform(v.ident.symbol, v.ident.tkn.clone()))
                }) {
                    return res;
                }
                
                io_symbol!(PushConstant);
                io_symbol!(Input);
                io_symbol!(Provide);
                io_symbol!(Output);

                Ok(ExprFnParamOriginFlavour::NotParam)
            }

            Expr::Index(i) => self.handle_expr_2(&mut i.array, scope),
            Expr::TupleAccess(t) => self.handle_expr_2(&mut t.tuple, scope),
            Expr::This(_) => Ok(ExprFnParamOriginFlavour::This),
            _ => Ok(ExprFnParamOriginFlavour::NotParam)
        }
    }
    
    
    fn handle_expr_1(&mut self, expr: &mut Expr, scope: &SharedScope) -> parser::Result<ExprFnParamOriginFlavour> { // one sec max
        macro_rules! read {
            ($expr:expr) => {
                let expr = self.handle_expr_1($expr, scope)?;
                self.handle_for_read(expr, scope)?;
            };
        }
        match expr {
            Expr::Unary(u) => {
                read!(&mut u.expr);
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::Binary(b) => { 
                read!(&mut b.lhs);
                read!(&mut b.rhs);
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::FnCall(f) => {
                self.handle_fn_call(&f.ident, scope)?;
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::AccessFnCall(a) => {
                read!(&mut a.parent);
                self.handle_fn_call(&a.ident, scope)?;
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::BuiltinFnCall(b) => {
                for (expr, _) in &mut b.args {
                    read!(expr);
                } 
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::Access(a) => self.handle_expr_1(&mut a.parent, scope),
            Expr::Variable(v) => {
                if let Some(r) = symbol!((scope => v.ident.symbol) try as FnParam, sym => {
                    match sym.flavour {
                        FnParamFlavour::In => ExprFnParamOriginFlavour::In(sym.id),
                        FnParamFlavour::Out => ExprFnParamOriginFlavour::Out(sym.id, v.ident.tkn.clone()),
                        FnParamFlavour::InOut => ExprFnParamOriginFlavour::InOut(sym.id),
                    }
                }) {
                    return Ok(r);
                }

                macro_rules! io_symbol {
                    ($ty:ident) => {
                        if let Some(res) = symbol!((scope => v.ident.symbol) try as $ty, _sym => {
                            Ok(ExprFnParamOriginFlavour::$ty(v.ident.tkn.clone()))
                        }) {
                            return res;
                        }
                    };
                }

                if let Some(res) = symbol!((scope => v.ident.symbol) try as Uniform, _sym => {
                    Ok(ExprFnParamOriginFlavour::Uniform(v.ident.symbol, v.ident.tkn.clone()))
                }) {
                    return res;
                }

                io_symbol!(PushConstant);
                io_symbol!(Input);
                io_symbol!(Provide);
                io_symbol!(Output);

                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::Literal(_) => Ok(ExprFnParamOriginFlavour::NotParam),
            Expr::Index(i) => {
                read!(&mut i.index);
                self.handle_expr_1(&mut i.array, scope)
            },
            Expr::Ternary(t) => {
                read!(&mut t.cond);
                read!(&mut t.yes);
                read!(&mut t.no);
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::PreFix(p) => {
                let expr = self.handle_expr_1(&mut p.expr, scope)?;
                self.handle_for_read(expr.clone(), scope)?;
                self.handle_for_write(expr, scope)?;
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::PostFix(p) => {
                let expr = self.handle_expr_1(&mut p.expr, scope)?;
                self.handle_for_read(expr.clone(), scope)?;
                self.handle_for_write(expr, scope)?;
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::Tuple(t) => {
                for (expr, _) in &mut t.args {
                    read!(expr);
                }
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::Array(a) => {
                for (expr, _) in &mut a.args {
                    read!(expr);
                }
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::Block(b) => {
                for stmt in &mut b.stmts {
                    self.handle_stmt(stmt, &b.scope)?;
                }
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::Assign(a) => {
                let expr = self.handle_expr_1(&mut a.lhs, scope)?;
                self.handle_for_write(expr, scope)?;
                read!(&mut a.rhs);
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::TupleAccess(t) => self.handle_expr_1(&mut t.tuple, scope),
            Expr::This(_) => Ok(ExprFnParamOriginFlavour::This),
            Expr::As(a) => {
                read!(&mut a.expr);
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::Construct(c) => {
                for (param, _) in &mut c.fields {
                    read!(&mut param.expr);
                }
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::Constructor(c) => {
                for (expr, _) in &mut c.args {
                    read!(expr);
                }
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            Expr::If(i) => {
                read!(&mut i.cond);
                self.handle_stmt(&mut i.branch, scope)?;
                self.handle_stmt(&mut i.else_branch, scope)?;
                Ok(ExprFnParamOriginFlavour::NotParam)
            },
            
            Expr::Nonuniform(_) => unreachable!(),
        }
    }

    fn handle_fn_call(&mut self, ident: &Ident, scope: &SharedScope) -> parser::Result<()> {
        let caller = self.function_stack.last().copied().unwrap_or(scope.borrow().access_id);
        self.called_by.entry(ident.symbol).or_insert(vec![]).push(caller);
        self.calls.entry(caller).or_insert(vec![]).push(ident.symbol); // i shall went consume

        if let Some(mut queue) = self.calls.get(&ident.symbol).cloned() {
            let mut processed = HashSet::with_hasher(U64IdentityHasher::default());

            while !queue.is_empty() {
                let sym = queue.pop().unwrap();

                if sym == caller {
                    symbol!((scope => sym) as Function, sym => {
                        return Err(ParseErr {
                            ty: ParseErrType::RecuriveFunctionCall(sym.name.val.clone()),
                            ctx: ident.tkn.clone(),
                            hint: Some("VKSL and other shading languages do not allow recursive function calls".to_string()),
                        });
                    });
                }

                if !processed.insert(sym) {
                    continue;
                }

                if let Some(calls) = self.calls.get(&sym) {
                    queue.reserve(calls.len());
                    for call in calls {
                        queue.push(*call);
                    }
                }
            }
        }
        Ok(())
    }
}