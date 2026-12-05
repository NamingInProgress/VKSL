use mvutils::utils::TetrahedronOp;
use crate::parser::ast::PrimitiveType;
use crate::parser::err::{ParseErr, ParseErrType};
use crate::scope::{SharedScope, SymbolId};
use crate::scope::ast::{Ast, Literal};
use crate::scope::ast::expr::{BinExpr, Expr, LitExpr, UnaryExpr};
use crate::scope::ast::stmt::Stmt;
use crate::scope::ast::ty::Type;
use crate::token::{Operator, TokCtx};
use crate::{parser, symbol};


// I'm not an interface, but I Resolve Types!
pub struct ITypeResolver {
    call_stack: Vec<SymbolId>,
    expected_returns: Vec<Type>,
    returned: bool,
    yieldable: bool,
    yielded: bool,
    yield_ty: Option<Type>,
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

impl ITypeResolver {
    pub fn new() -> Self {
        ITypeResolver {
            call_stack: vec![],
            expected_returns: vec![],
            returned: false,
            yieldable: false,
            yielded: false,
            yield_ty: None,
        }
    }

    pub fn resolve_types(&mut self, ast: &mut Ast, scope: &SharedScope) -> parser::Result<()> {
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

        macro_rules! ensure_cond {
            ($ty:ident, $ctx:expr) => {
                if $ty != PrimitiveType::Bool.into() {
                    return Err(ParseErr {
                        ty: ParseErrType::IllegalConditionType($ty),
                        ctx: $ctx,
                        hint: Some("conditions must always resolve to a boolean".to_string()),
                    });
                }
            };
        }

        match stmt {

            Stmt::Return(r) => {
                if self.expected_returns.is_empty() {
                    return Err(ParseErr {
                        ty: ParseErrType::ReturnNotAllowed,
                        ctx: r.return_tkn,
                        hint: Some("returns can only be used inside functions".to_string()),
                    });
                }

                let expected = self.expected_returns.last().unwrap().clone();

                if let Some(expr) = &mut r.expr {
                    if expected == Type::Void {
                        return Err(ParseErr {
                            ty: ParseErrType::ReturnValueNotAllowed,
                            ctx: r.return_tkn,
                            hint: None,
                        });
                    }

                    let ty = self.handle_expr(expr, scope)?;

                    if ty != expected {
                        return Err(ParseErr {
                            ty: ParseErrType::MismatchedReturnTypes(expected, ty),
                            ctx: r.return_tkn,
                            hint: None,
                        });
                    }
                } else {
                    if expected != Type::Void {
                        return Err(ParseErr {
                            ty: ParseErrType::ReturnValueRequired,
                            ctx: r.return_tkn,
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
                        ctx: y.yield_tkn,
                        hint: Some("yields can only be used inside expression blocks".to_string()),
                    });
                }

                let ty = self.handle_expr(&mut y.expr, scope)?;

                if let Some(previous_yield) = &self.yield_ty {
                    if &ty != previous_yield {
                        return Err(ParseErr {
                            ty: ParseErrType::MismatchedYieldTypes(previous_yield, ty),
                            ctx: y.yield_tkn,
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

                ensure_cond!(ty, TokCtx::merge(i.l_paren, i.r_paren));

                debug_assert!(!self.yielded); // i cannot imagine this being false
                debug_assert!(!self.returned);

                self.handle_stmt(&mut i.branch, scope)?;

                // unless the retard known as myself fucks this up later these should never be both true
                debug_assert!(!self.returned || !self.yielded);
                let true_yielded = self.yielded;
                let true_returned = self.returned;
                self.yielded = false;
                self.returned = false;

                opt_stmt!(i.else_branch, {
                    debug_assert!(!self.returned || !self.yielded);
                    self.yielded = (true_yielded || true_returned) && (self.yielded || self.returned) && (self.yielded || true_yielded);
                    self.returned &= true_returned;
                });
            }
            Stmt::For(f) => {
                opt_expr!(f.start_cond, &f.scope);
                opt_expr!(f.cond, &f.scope; ty => {
                    ensure_cond!(ty, TokCtx::merge(f.semi1_tkn, f.semi2_tkn));
                });
                opt_expr!(f.after_run, &f.scope);

                debug_assert!(!self.yielded);
                debug_assert!(!self.returned);

                self.handle_stmt(&mut f.block, &f.scope)?;
                debug_assert!(!self.returned || !self.yielded);

                if f.cond.is_some() {
                    self.returned = false;
                    self.yielded = false;
                }
            }
            Stmt::While(w) => {
                let ty = self.handle_expr(&mut w.cond, scope)?;

                ensure_cond!(ty, TokCtx::merge(w.l_paren, w.r_paren));

                debug_assert!(!self.yielded);
                debug_assert!(!self.returned);

                self.handle_stmt(&mut w.block, scope)?;
                debug_assert!(!self.returned || !self.yielded);

                // idk i dont think we can guarantee at least 1 run of the loop as of this level of ast
                self.returned = false;
                self.yielded = false;
            }
            Stmt::MethodDecl(s) => {
                let ty = symbol!((scope => s.symbol) as mut Function, sym => {
                    sym.return_type.clone()
                });
                stmt!(s.block => TypeExpectation::Return(ty));
            }
            Stmt::VarDecl(_) => {}
            Stmt::ConstDecl(_) => {}
            Stmt::Break(_) => {}
            Stmt::Continue(_) => {}
            Stmt::Extension(_) => {}
            Stmt::Input(_) => {}
            Stmt::Output(_) => {}
            Stmt::Provide(_) => {}
            Stmt::PushConstants(_) => {}
            Stmt::Uniform(_) => {}
            Stmt::Struct(_) => {}
            Stmt::Block(_) => {}
            Stmt::Compound(_) => {}
            Stmt::Expr(_) => {}
            Stmt::Semi(_) => {}
        }

        Ok(())
    }

    fn handle_expr(&mut self, expr: &mut Expr, scope: &SharedScope) -> parser::Result<Type> {
        match expr {
            Expr::Unary(a) => handle_un_op(a, scope)?,
            Expr::Binary(b) => handle_bin_op(b, scope)?,
            Expr::FnCall(_) => {}
            Expr::BuiltinFnCall(_) => {}
            Expr::Access(_) => {}
            Expr::Variable(_) => {}
            Expr::Literal(_) => {}
            Expr::Index(_) => {}
            Expr::Ternary(_) => {}
            Expr::PreFix(_) => {}
            Expr::PostFix(_) => {}
            Expr::Tuple(_) => {}
            Expr::Array(_) => {}
            Expr::Block(_) => {}
            Expr::Assign(_) => {}
            Expr::Nonuniform(_) => {}
            Expr::TupleAccess(_) => {}
            Expr::AccessFnCall(_) => {}
            Expr::This(_) => {}
            Expr::As(_) => {}
            Expr::Construct(_) => {}
            Expr::Constructor(_) => {}
            Expr::If(i) => {
                // let ret = stmt!(i.branch);
                // opt_stmt!(i.else_branch, else_ret => {
                //     if ret != else_ret {
                //         return Err(ParseErr {
                //             hint: Some(format!("consider changing the return type of the else block to `{ret}`")),
                //             ty: ParseErrType::IfBranchReturnMismatch(ret, else_ret),
                //             ctx: i.if_tkn.clone(),
                //         });
                //     }
                // });
                // if ret != Type::Void && i.else_branch.is_none() {
                //     return Err(ParseErr {
                //         hint: Some(format!("consider adding an else block which returns a `{ret}`")),
                //         ty: ParseErrType::MissingRequiredElse(ret),
                //         ctx: i.if_tkn.clone(),
                //     })
                // }
            }
        }

        Ok(Type::Void)
    }

    #[allow(unused)]
    fn handle_un_op(&mut self, expr: &mut UnaryExpr, scope: &SharedScope) -> parser::Result<Type> {
        let ty = self.handle_expr(&mut expr.expr, scope)?;
        expr.ty = Some(ty.clone());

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

    fn handle_bin_op(&mut self, expr: &mut BinExpr, scope: &SharedScope) -> parser::Result<Type> {
        let lhs_ty = self.handle_expr(&mut expr.lhs, scope)?;
        let rhs_ty = self.handle_expr(&mut expr.rhs, scope)?;
        // TODO: fix this because like what if you have f32 == i32, thats valid and the type should be bool lmao
        expr.ty = Some(lhs_ty.clone());

        macro_rules! check_primitives_both_eq {
            (
                $lhs_ty:ident,
                $rhs_ty:ident,
                $ctx:expr,
                $inner_hint:literal,
                $hint:literal,
                ($($t:ident),*)
            ) => {{
                let l = check_primitives!(lhs_ty, expr.op_tkn.clone(), "Try using a boolean type", (Bool, BVec2, BVec3, BVec4))?;
                let r = check_primitives!(rhs_ty, expr.op_tkn.clone(), "Try using a boolean type", (Bool, BVec2, BVec3, BVec4))?;

                if l != r {
                    return Err(ParseErr {
                        ty: ParseErrType::InvalidBinaryOperationForTypes(l, r, expr.op),
                        ctx: expr.op_tkn.clone(),
                        hint: Some("Try replacing one with the correct type".to_string())
                    })
                }
            }};
        }

        match &expr.op {
            Operator::And | Operator::Or => {
                check_primitives_both_eq!(lhs_ty, rhs_ty, expr.op_tkn.clone(), "Try using a boolean type", "Try replacing one with a boolean type",
                    (Bool, BVec2, BVec3, BVec4))
            }

            Operator::BitAnd | Operator::BitOr | Operator::BitXor => {
                check_primitives_both_eq!(lhs_ty, rhs_ty, expr.op_tkn.clone(), "Try using an int or uint type", "Try replacing one with a int or uint type",
                    (IntLit, UIntLit, IVec2, UVec2, IVec3, UVec3, IVec4, UVec4))
            }

            Operator::Plus => {}
            Operator::Minus => {}
            Operator::Mul => {}
            Operator::Div => {}
            Operator::Modulo => {}

            Operator::Greater | Operator::GreaterEq | Operator::Less | Operator::LessEq => {
                check_primitives_both_eq!(lhs_ty, rhs_ty, expr.op_tkn.clone(), "Try using an int, uint, f32 or f64 type", "Try replacing one with a int, uint, f32 or f64 type",
                    (IntLit, UIntLit, FloatLit, DoubleLit))
            }

            op if matches!(op, Operator::EqEq | Operator::Neq) => {
                if let Type::Primitive(a) = lhs_ty {
                    
                }
                let lit = if lhs.lit.primitive_ty().is_some() {
                    let (lhs, rhs) = Literal::try_cast(lhs.lit, rhs.lit).map_err(|t| ParseErr {
                        ty: t,
                        hint: Some("Try using types that can be implicitly cast".to_string()),
                        ctx: ctx.clone()
                    })?;
                    lhs == rhs
                } else {
                    lhs.lit == rhs.lit
                };

                // lets gooo tetrahedron operator ftw
                let lit = Literal::BoolLit((op == Operator::EqEq).yn(lit, !lit));

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }

            Operator::Lsh => {}
            Operator::Rsh => {}
            Operator::LogicalRsh => {}

            Operator::Merge => {}

            op => unreachable!("parser generated binop for {}", op),
        }

        todo!();
    }
}
