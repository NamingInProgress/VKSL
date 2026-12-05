use crate::{parser, symbol};
use crate::parser::ast::PrimitiveType;
use crate::parser::err::{ParseErr, ParseErrType};
use crate::scope::ast::Ast;
use crate::scope::ast::expr::{BinExpr, Expr, LitExpr, UnaryExpr};
use crate::scope::ast::stmt::Stmt;
use crate::scope::ast::ty::Type;
use crate::scope::SharedScope;
use crate::token::{Operator, TokCtx};

pub fn resolve_types(mut ast: Ast, scope: &SharedScope) -> parser::Result<Ast> {
    for stmt in &mut ast {
        handle_stmt(stmt, scope, None)?;
    }
    Ok(ast)
}

enum TypeExpectation {
    None,
    Return(Type),
    Yield(Type),
    ExplicitNone
}

fn handle_stmt(stmt: &mut Stmt, scope: &SharedScope, expects_output: Option<Type>) -> parser::Result<Type> {
    macro_rules! opt_expr {
        ($path:expr) => {
            if let Some(expr) = $path.as_mut() {
                handle_expr(expr, scope)?;
            }
        };
    }
    macro_rules! opt_stmt {
        ($path:expr) => {
            if let Some(stmt) = $path.as_mut() {
                handle_stmt(stmt, scope, expects_output.clone())?;
            }
        };
        ($path:expr, $out:ident => $code:block) => {
            if let Some(stmt) = $path.as_mut() {
                let $out = handle_stmt(stmt, scope, expects_output.clone())?;
                $code
            }
        };
    }
    macro_rules! stmt {
        ($path:expr) => {
            handle_stmt(&mut $path, scope, expects_output.clone())?
        };
        ($path:expr => $out:expr) => {
            handle_stmt(&mut $path, scope, $out)?
        };
        ($path:expr, $scope:expr) => {
            handle_stmt(&mut $path, $scope, expects_output.clone())?
        };
        ($path:expr, $scope:expr => $out:expr) => {
            handle_stmt(&mut $path, $scope, $out)?
        };
    }
    match stmt {
        Stmt::If(i) => {
            handle_expr(&mut i.cond, scope)?;
            let ret = stmt!(i.branch);
            opt_stmt!(i.else_branch, else_ret => {
                if ret != else_ret {
                    return Err(ParseErr {
                        hint: Some(format!("consider changing the return type of the else block to `{ret}`")),
                        ty: ParseErrType::IfBranchReturnMismatch(ret, else_ret),
                        ctx: i.if_tkn.clone(),
                    });
                }
            });
            if ret != Type::Void && i.else_branch.is_none() {
                return Err(ParseErr {
                    hint: Some(format!("consider adding an else block which returns a `{ret}`")),
                    ty: ParseErrType::MissingRequiredElse(ret),
                    ctx: i.if_tkn.clone(),
                })
            }
            Ok(ret)
        }
        Stmt::For(f) => {
            opt_expr!(f.start_cond);
            opt_expr!(f.cond);
            opt_expr!(f.after_run);
            Ok(stmt!(f.block => Some(Type::Void)))
        }
        Stmt::While(w) => {
            handle_expr(&mut w.cond, scope)?;
            stmt!(w.block);
        }
        Stmt::MethodDecl(s) => {
            let ty = symbol!((scope => s.symbol) as mut Function, sym => {
                sym.return_type.clone()
            });
            stmt!(s.block => Some(ty));
        }
        Stmt::VarDecl(_) => {}
        Stmt::ConstDecl(_) => {}
        Stmt::Return(_) => {}
        Stmt::Yield(_) => {}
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
}

fn handle_expr(expr: &mut Expr, scope: &SharedScope) -> parser::Result<Type> {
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
    }

    Ok(Type::Void)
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

#[allow(unused)]
fn handle_un_op(expr: &mut UnaryExpr, scope: &SharedScope) -> parser::Result<Type> {
    let ty = handle_expr(&mut expr.expr, scope)?;

    match &expr.op {
        Operator::Minus => {
            if let Type::Primitive(pr) = &ty {
                if matches_prim!(pr.ty, (Int, F32, F64, Vec2, IVec2, DVec2, Vec3, IVec3, DVec3, Vec4, IVec4, DVec4, Mat2,
                    Mat3, Mat4, Mat2x3, Mat2x4, Mat3x2, Mat3x4, Mat4x2, Mat4x3, DMat2, DMat3, DMat4, DMat2x3, DMat2x4, DMat3x2, DMat3x4, DMat4x2, DMat4x2)) {
                    return Ok(ty)
                }
            }

            Err(ParseErr {
                ty: ParseErrType::InvalidUnaryOperatorType(ty),
                ctx: expr.op_tkn.clone(),
                hint: Some("Try negating a type such as f32, ivec4, dmat4x2".to_string()),
            })
        }
        Operator::BitNegate => {
            if let Type::Primitive(pr) = &ty {
                if matches_prim!(pr.ty, (Int, UInt, IVec2, UVec2, IVec3, UVec3, IVec4, UVec4)) {
                    return Ok(ty)
                }
            }

            Err(ParseErr {
                ty: ParseErrType::InvalidUnaryOperatorType(ty),
                ctx: expr.op_tkn.clone(),
                hint: Some("Try negating a type such as int, uvec4, ivec3".to_string()),
            })
        }
        Operator::Not => {
            if let Type::Primitive(pr) = &ty {
                if matches_prim!(pr.ty, (Bool, BVec2, BVec3, BVec4)) {
                    return Ok(ty)
                }
            }

            Err(ParseErr {
                ty: ParseErrType::InvalidUnaryOperatorType(ty),
                ctx: expr.op_tkn.clone(),
                hint: Some("Try negating a type such as int, uvec4, ivec3".to_string()),
            })
        }
        op => unreachable!("parser generated unary expr with illegal operator '{}'", op)
    }
}

fn handle_bin_op(expr: &mut BinExpr, scope: &SharedScope) -> parser::Result<Type> {
    let lhs_ty = handle_expr(&mut expr.lhs, scope)?;
    let rhs_ty = handle_expr(&mut expr.rhs, scope)?;

    match &expr.op {
        Operator::And => {}
        Operator::Or => {}

        Operator::BitAnd => {}
        Operator::BitOr => {}
        Operator::BitXor => {}

        Operator::Plus => {}
        Operator::Minus => {}
        Operator::Mul => {}
        Operator::Div => {}
        Operator::Modulo => {}

        Operator::Greater => {}
        Operator::GreaterEq => {}
        Operator::Less => {}
        Operator::LessEq => {}

        op if matches!(op, Operator::EqEq | Operator::Neq) => {}

        Operator::Lsh => {}
        Operator::Rsh => {}
        Operator::LogicalRsh => {}

        Operator::Merge => {}

        op => unreachable!("parser generated binop for {}", op),
    }

    todo!();
}
