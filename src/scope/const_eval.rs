use crate::compiler::VkslCompiler;
use crate::parser::ast::{PrimitivePrimitiveType, PrimitiveType};
use crate::parser::err::{ParseErr, ParseErrType};
use crate::scope::ast::expr::{Expr, LitExpr};
use crate::scope::ast::stmt::{ExprStmt, Stmt};
use crate::scope::ast::ty::{ArrayType, StructRef, TupleDef, Type};
use crate::scope::ast::{Ast, Literal};
use crate::scope::builtins::BuiltinFnError;
use crate::scope::{SharedScope, SwizzlePart, Symbol};
use crate::token::utils::generate_dummy_expression;
use crate::token::{Operator, TokCtx};
use crate::{critical_error, parser, symbol};
use itertools::Itertools;
use mvutils::enum_val_ref_mut;
use mvutils::utils::TetrahedronOp;
use num_traits::PrimInt;
use std::collections::{HashMap, HashSet};

pub fn __inner_map2<const N: usize, T, U, R, F: Fn(T, U) -> R>(
    a: [T; N],
    b: [U; N],
    f: F,
) -> [R; N] {
    a.into_iter()
        .zip(b.into_iter())
        .map(|(a, b)| f(a, b))
        .collect_array::<N>()
        .unwrap()
}

pub fn __inner_map3<const N: usize, T, U, V, R, F: Fn(T, U, V) -> R>(
    a: [T; N],
    b: [U; N],
    c: [V; N],
    f: F,
) -> [R; N] {
    a.into_iter()
        .zip(b.into_iter())
        .zip(c.into_iter())
        .map(|((a, b), c)| f(a, b, c))
        .collect_array::<N>()
        .unwrap()
}

pub struct ConstEval<'compiler> {
    compiler: &'compiler mut VkslCompiler,
}

impl<'compiler> ConstEval<'compiler> {
    pub fn new(compiler: &'compiler mut VkslCompiler) -> Self {
        ConstEval { compiler }
    }

    pub fn handle(&mut self, ast: Ast, scope: &SharedScope) -> parser::Result<Ast> {
        let mut new_ast = Vec::with_capacity(ast.len());
        for stmt in ast {
            new_ast.push(self.handle_stmt(stmt, scope)?);
        }
        Ok(new_ast)
    }

    fn handle_stmt(&mut self, stmt: Stmt, scope: &SharedScope) -> parser::Result<Stmt> {
        macro_rules! optional_stmt {
            ($s:ident,$f:ident) => {
                if let Some(stmt) = $s.$f.take() {
                    $s.$f = Some(Box::new(self.handle_stmt(*stmt, scope)?))
                }
            };
        }
        macro_rules! optional_expr {
            ($s:ident,$f:ident) => {
                if let Some(expr) = $s.$f.take() {
                    $s.$f = Some(self.handle_non_const_expr(expr, scope)?)
                }
            };
        }
        macro_rules! optional_ty {
            ($s:ident,$f:ident,$scope:ident) => {
                if let Some(ty) = $s.$f.take() {
                    $s.$f = Some(self.handle_type(ty, $scope)?);
                }
            };
        }
        Ok(match stmt {
            Stmt::If(mut s) => {
                s.cond = self.handle_non_const_expr(s.cond, scope)?;
                s.branch = Box::new(self.handle_stmt(*s.branch, scope)?);
                if let Some(branch) = s.else_branch {
                    s.else_branch = Some(Box::new(self.handle_stmt(*branch, scope)?))
                }
                Stmt::If(s)
            }
            Stmt::For(mut s) => {
                optional_expr!(s, start_cond);
                optional_expr!(s, cond);
                optional_expr!(s, after_run);
                s.block = Box::new(self.handle_stmt(*s.block, &s.scope)?);
                Stmt::For(s)
            }
            Stmt::While(mut s) => {
                s.cond = self.handle_non_const_expr(s.cond, scope)?;
                s.block = Box::new(self.handle_stmt(*s.block, scope)?);
                Stmt::While(s)
            }
            Stmt::MethodDecl(mut s) => {
                let sub_scope = &s.scope;
                symbol!((scope => s.symbol) as mut Function, sym => {
                    for field in &sym.params {
                        symbol!((sub_scope => *field) as mut FnParam, field_sym => {
                            field_sym.ty = self.handle_type(field_sym.ty.clone(), scope)?;
                        });
                    }
                    sym.return_type = self.handle_type(sym.return_type.clone(), sub_scope)?;
                });

                s.block = Box::new(self.handle_stmt(*s.block, scope)?);
                Stmt::MethodDecl(s)
            }
            Stmt::VarDecl(s) => {
                symbol!((scope => s.symbol) as mut Variable, sym => {
                    optional_expr!(sym, init);
                    optional_ty!(sym, ty, scope);
                });
                Stmt::VarDecl(s)
            }
            Stmt::ConstDecl(s) => {
                if self.compiler.options.optimization.force_cost_eval {
                    symbol!((scope => s.symbol) as mut Variable, sym => {
                        if sym.constant.is_none() {
                            optional_ty!(sym, ty, scope);
                            sym.is_currently_being_visited = true;
                            let lit = self.handle_const_expr(sym.init.take().expect("const init must exist"), scope)?;
                            sym.constant = Some(lit.clone());
                            if sym.ty.as_ref().expect("all consts have type") != &lit.lit.ty() {
                                return Err(ParseErr {
                                    ty: ParseErrType::TypeError(sym.ty.take().unwrap(), lit.lit.ty()),
                                    hint: Some(format!("consider changing type of the constant: `const {}: {} = {};`", sym.name.val, lit.lit.ty().as_raw(), lit.lit_tkn)),
                                    ctx: lit.lit_tkn,
                                })
                            }
                            sym.init = Some(Expr::Literal(lit));
                            sym.is_currently_being_visited = false;
                        }
                    });
                } else {
                    symbol!((scope => s.symbol) as mut Variable, sym => {
                        if sym.constant.is_none() {
                            optional_expr!(sym, init);
                            optional_ty!(sym, ty, scope);
                        }
                    });
                }
                Stmt::ConstDecl(s)
            }
            Stmt::Return(mut r) => {
                optional_expr!(r, expr);
                Stmt::Return(r)
            }
            Stmt::Yield(mut y) => {
                y.expr = self.handle_non_const_expr(y.expr, scope)?;
                Stmt::Yield(y)
            }
            Stmt::Input(i) => {
                symbol!((scope => i.symbol) as mut Input, sym => {
                   sym.ty = Some(self.handle_type(sym.ty.take().expect("shader-specific entries have a type"), scope)?);
                });

                Stmt::Input(i)
            }
            Stmt::Output(o) => {
                symbol!((scope => o.symbol) as mut Output, sym => {
                    sym.ty = Some(self.handle_type(sym.ty.take().expect("shader-specific entries have a type"), scope)?);
                });

                Stmt::Output(o)
            }
            Stmt::Provide(p) => {
                symbol!((scope => p.symbol) as mut Provide, sym => {
                    sym.ty = Some(self.handle_type(sym.ty.take().expect("shader-specific entries have a type"), scope)?);
                });

                Stmt::Provide(p)
            }
            Stmt::PushConstants(p) => {
                symbol!((scope => p.symbol) as mut PushConstant, sym => {
                   sym.ty = Some(self.handle_type(sym.ty.take().expect("shader-specific entries have a type"), scope)?);
                });

                Stmt::PushConstants(p)
            }
            Stmt::Uniform(u) => {
                symbol!((scope => u.symbol) as mut Uniform, sym => {
                    sym.ty = self.handle_type(sym.ty.clone(), scope)?;
                });

                Stmt::Uniform(u)
            }
            Stmt::Struct(mut s) => {
                let struct_scope = &s.scope;
                symbol!((scope => s.symbol) as mut Struct, sym => {
                    if sym.resolved_fields.is_none() {
                        let mut resolved_fields = HashMap::new();
                        sym.is_currently_being_visited = true;
                        for field in &sym.fields {
                            symbol!((struct_scope => *field) as mut Field, field_sym => {
                                field_sym.ty = self.handle_type(field_sym.ty.clone(), scope)?;
                                resolved_fields.insert(field_sym.name.val.clone(), (field_sym.ty.clone(), *field));
                            });
                        }
                        sym.is_currently_being_visited = false;
                        sym.resolved_fields = Some(resolved_fields);
                    }

                    let mut new_methods = Vec::with_capacity(s.methods.len());
                    for mut meth_body in s.methods.drain(..) {
                        let sub_scope = &meth_body.scope;
                        symbol!((scope => meth_body.symbol) as mut Function, sym => {
                            for field in &sym.params {
                                symbol!((sub_scope => *field) as mut FnParam, field_sym => {
                                    field_sym.ty = self.handle_type(field_sym.ty.clone(), sub_scope)?;
                                });
                            }

                            sym.return_type = self.handle_type(sym.return_type.clone(), sub_scope)?;

                            meth_body.block = Box::new(self.handle_stmt(*meth_body.block, scope)?);
                            new_methods.push(meth_body);
                        });
                    }

                    s.methods = new_methods;
                });

                Stmt::Struct(s)
            }
            Stmt::Block(mut b) => {
                b.stmts = self.handle_block(b.stmts, &b.scope)?;
                Stmt::Block(b)
            }
            Stmt::Compound(mut c) => {
                c.components = self.handle_block(c.components, scope)?;
                Stmt::Compound(c)
            }
            Stmt::Expr(ExprStmt {
                expr: Expr::Block(mut b),
                semi_tkn,
            }) => {
                b.stmts = self.handle_block(b.stmts, &b.scope)?;
                Stmt::Expr(ExprStmt {
                    expr: Expr::Block(b),
                    semi_tkn,
                })
            }
            Stmt::Expr(mut e) => {
                e.expr = self.handle_non_const_expr(e.expr, scope)?;
                Stmt::Expr(e)
            }
            s => s,
        })
    }

    fn handle_block<I: IntoIterator<Item = Stmt>>(
        &mut self,
        block: I,
        scope: &SharedScope,
    ) -> parser::Result<Vec<Stmt>> {
        let mut vec = vec![];
        for item in block {
            vec.push(self.handle_stmt(item, scope)?);
        }
        Ok(vec)
    }

    fn handle_type(&mut self, ty: Type, scope: &SharedScope) -> parser::Result<Type> {
        match ty {
            Type::Primitive(p) => Ok(Type::Primitive(p)),
            Type::Builtin(ty) => Ok(Type::Builtin(ty)),
            Type::ArrayOf(mut a) => {
                if let Some(dim) = a.dimension.take() {
                    let value = self.handle_const_expr(*dim, scope)?;
                    let i = match value.lit {
                        Literal::UIntLit(u) => u,
                        Literal::IntLit(i) if i >= 0 => i as u32,
                        Literal::IntLit(i) => {
                            return Err(ParseErr {
                                ty: ParseErrType::NegativeArraySize(i),
                                ctx: value.lit_tkn,
                                hint: Some(format!(
                                    "try making the array size positive: `{}[{}]`",
                                    a.component.as_raw(),
                                    -i
                                )),
                            });
                        }
                        Literal::FloatLit(_) | Literal::DoubleLit(_) => {
                            return Err(ParseErr {
                                ty: ParseErrType::IllegalArrayDim(value.lit.ty()),
                                hint: Some(format!(
                                    "try casting the size to a uint: `{}[{} as uint]`",
                                    a.component.as_raw(),
                                    value.lit_tkn
                                )),
                                ctx: value.lit_tkn,
                            });
                        }
                        _ => {
                            return Err(ParseErr {
                                ty: ParseErrType::IllegalArrayDim(value.lit.ty()),
                                ctx: value.lit_tkn,
                                hint: Some(format!(
                                    "Try replacing the array dimension with a constant that evaluates to an unsigned integer like `{}[12u + 10u]`",
                                    *a.component
                                )),
                            });
                        }
                    };
                    a.evaluated = Some(i);
                    a.evaluated_tok = Some(value.lit_tkn.clone());
                    a.dimension = Some(Box::new(Expr::Literal(value)));
                    Ok(Type::ArrayOf(a))
                } else {
                    Ok(Type::ArrayOf(a))
                }
            }
            Type::StructRef(s) => {
                // in theory if we have a ref to a struct, we must have a def of it somewhere, so it must have already been processed
                Ok(Type::StructRef(s))
            }
            Type::StructDef(mut s) => {
                let struct_scope = &s.scope;
                symbol!((scope => s.sym) as mut Struct, sym => {
                    if sym.resolved_fields.is_none() {
                        let mut resolved_fields = HashMap::new();
                        sym.is_currently_being_visited = true;
                        for field in &sym.fields {
                            symbol!((struct_scope => *field) as mut Field, field_sym => {
                                field_sym.ty = self.handle_type(field_sym.ty.clone(), scope)?;
                                resolved_fields.insert(field_sym.name.val.clone(), (field_sym.ty.clone(), *field));
                            });
                        }
                        sym.is_currently_being_visited = false;
                        sym.resolved_fields = Some(resolved_fields);
                    }

                    let mut new_methods = Vec::with_capacity(s.methods.len());
                    for mut meth_body in s.methods.drain(..) {
                        let sub_scope = &meth_body.scope;
                        symbol!((scope => meth_body.symbol) as mut Function, sym => {
                            for field in &sym.params {
                                symbol!((sub_scope => *field) as mut FnParam, field_sym => {
                                    field_sym.ty = self.handle_type(field_sym.ty.clone(), sub_scope)?;
                                });
                            }
                            sym.return_type = self.handle_type(sym.return_type.clone(), sub_scope)?;


                            meth_body.block = Box::new(self.handle_stmt(*meth_body.block, scope)?);
                            new_methods.push(meth_body);
                        });
                    }

                    s.methods = new_methods;
                });

                Ok(Type::StructDef(s))
            }
            Type::Tuple(mut t) => {
                let mut new_types = Vec::with_capacity(t.types.len());
                for (ty, tok) in t.types.drain(..) {
                    let new_ty = self.handle_type(ty, scope)?;
                    new_types.push((new_ty, tok));
                }
                t.types = new_types;
                Ok(Type::Tuple(t))
            }
            Type::Void => Ok(Type::Void),
            Type::Never | Type::Unknown => unreachable!(),
        }
    }

    fn handle_non_const_expr(&mut self, expr: Expr, scope: &SharedScope) -> parser::Result<Expr> {
        match expr {
            Expr::Unary(mut u) => {
                u.expr = Box::new(self.handle_non_const_expr(*u.expr, scope)?);
                Ok(Expr::Unary(u))
            }
            Expr::Binary(mut b) => {
                b.lhs = Box::new(self.handle_non_const_expr(*b.lhs, scope)?);
                b.rhs = Box::new(self.handle_non_const_expr(*b.rhs, scope)?);
                Ok(Expr::Binary(b))
            }
            Expr::FnCall(mut f) => {
                let mut new_args = Vec::with_capacity(f.args.len());
                for (arg, tok) in f.args.drain(..) {
                    let new_arg = self.handle_non_const_expr(arg, scope)?;
                    new_args.push((new_arg, tok));
                }
                f.args = new_args;
                Ok(Expr::FnCall(f))
            }
            Expr::BuiltinFnCall(mut f) => {
                let mut new_args = Vec::with_capacity(f.args.len());
                for (arg, tok) in f.args.drain(..) {
                    let new_arg = self.handle_non_const_expr(arg, scope)?;
                    new_args.push((new_arg, tok));
                }
                f.args = new_args;
                Ok(Expr::BuiltinFnCall(f))
            }
            Expr::Access(mut a) => {
                a.parent = Box::new(self.handle_non_const_expr(*a.parent, scope)?);
                Ok(Expr::Access(a))
            }
            Expr::Variable(v) => Ok(Expr::Variable(v)),
            Expr::Literal(l) => Ok(Expr::Literal(l)),
            Expr::Index(mut i) => {
                i.array = Box::new(self.handle_non_const_expr(*i.array, scope)?);
                i.index = Box::new(self.handle_non_const_expr(*i.index, scope)?);
                Ok(Expr::Index(i))
            }
            Expr::Ternary(mut t) => {
                t.cond = Box::new(self.handle_non_const_expr(*t.cond, scope)?);
                t.yes = Box::new(self.handle_non_const_expr(*t.yes, scope)?);
                t.no = Box::new(self.handle_non_const_expr(*t.no, scope)?);
                Ok(Expr::Ternary(t))
            }
            Expr::PreFix(mut p) => {
                p.expr = Box::new(self.handle_non_const_expr(*p.expr, scope)?);
                Ok(Expr::PreFix(p))
            }
            Expr::PostFix(mut p) => {
                p.expr = Box::new(self.handle_non_const_expr(*p.expr, scope)?);
                Ok(Expr::PostFix(p))
            }
            Expr::Tuple(mut t) => {
                let mut new_args = Vec::with_capacity(t.args.len());
                for (arg, tok) in t.args.drain(..) {
                    let new_arg = self.handle_non_const_expr(arg, scope)?;
                    new_args.push((new_arg, tok));
                }
                t.args = new_args;
                Ok(Expr::Tuple(t))
            }
            Expr::Array(mut a) => {
                let mut new_args = Vec::with_capacity(a.args.len());
                for (arg, tok) in a.args.drain(..) {
                    let new_arg = self.handle_non_const_expr(arg, scope)?;
                    new_args.push((new_arg, tok));
                }
                a.args = new_args;
                Ok(Expr::Array(a))
            }
            Expr::Block(mut b) => {
                let mut new_stmts = Vec::with_capacity(b.stmts.len());
                for stmt in b.stmts.drain(..) {
                    new_stmts.push(self.handle_stmt(stmt, &b.scope)?);
                }
                b.stmts = new_stmts;
                Ok(Expr::Block(b))
            }
            Expr::Assign(mut a) => {
                a.lhs = Box::new(self.handle_non_const_expr(*a.lhs, scope)?);
                a.rhs = Box::new(self.handle_non_const_expr(*a.rhs, scope)?);
                Ok(Expr::Assign(a))
            }
            Expr::Nonuniform(mut n) => {
                n.expr = Box::new(self.handle_non_const_expr(*n.expr, scope)?);
                Ok(Expr::Nonuniform(n))
            }
            Expr::TupleAccess(mut t) => {
                t.tuple = Box::new(self.handle_non_const_expr(*t.tuple, scope)?);
                Ok(Expr::TupleAccess(t))
            }
            Expr::AccessFnCall(mut a) => {
                a.parent = Box::new(self.handle_non_const_expr(*a.parent, scope)?);
                let mut new_args = Vec::with_capacity(a.args.len());
                for (arg, tok) in a.args.drain(..) {
                    let new_arg = self.handle_non_const_expr(arg, scope)?;
                    new_args.push((new_arg, tok));
                }
                a.args = new_args;
                Ok(Expr::AccessFnCall(a))
            }
            Expr::This(t) => Ok(Expr::This(t)),
            Expr::As(mut a) => {
                a.expr = Box::new(self.handle_non_const_expr(*a.expr, scope)?);
                a.target_ty = self.handle_type(a.target_ty, scope)?;
                Ok(Expr::As(a))
            }
            Expr::Construct(mut c) => {
                let mut new_fields = Vec::with_capacity(c.fields.len());
                for (mut field, tok) in c.fields.drain(..) {
                    field.expr = Box::new(self.handle_non_const_expr(*field.expr, scope)?);
                    new_fields.push((field, tok));
                }
                c.fields = new_fields;
                Ok(Expr::Construct(c))
            }
            Expr::Constructor(mut c) => {
                let mut new_args = Vec::with_capacity(c.args.len());
                for (arg, tok) in c.args.drain(..) {
                    let new_arg = self.handle_non_const_expr(arg, scope)?;
                    new_args.push((new_arg, tok));
                }
                c.args = new_args;
                Ok(Expr::Constructor(c))
            }
            Expr::If(mut s) => {
                s.cond = Box::new(self.handle_non_const_expr(*s.cond, scope)?);
                s.branch = Box::new(self.handle_stmt(*s.branch, scope)?);
                s.else_branch = Box::new(self.handle_stmt(*s.else_branch, scope)?);
                Ok(Expr::If(s))
            }
        }
    }

    fn handle_const_expr(&mut self, expr: Expr, scope: &SharedScope) -> parser::Result<LitExpr> {
        match expr {
            Expr::Unary(u) => {
                let literal = self.handle_const_expr(*u.expr, scope)?;
                self.apply_un_op(literal, u.op, u.op_tkn)
            }
            Expr::Binary(b) => {
                let lhs = self.handle_const_expr(*b.lhs, scope)?;
                let rhs = self.handle_const_expr(*b.rhs, scope)?;
                self.apply_bin_op(lhs, b.op, b.op_tkn, rhs)
            }
            Expr::BuiltinFnCall(mut f) => {
                let mut args = Vec::with_capacity(f.args.len());
                for (arg, _) in f.args.drain(..) {
                    let new_arg = self.handle_const_expr(arg, scope)?;
                    args.push(new_arg.lit);
                }

                let result = f.function.apply(args);

                let result = match result {
                    Ok(val) => val,
                    Err(BuiltinFnError::NotConstable) => {
                        return Err(ParseErr {
                            ty: ParseErrType::NotConstFunction(f.function),
                            ctx: f.name_tkn,
                            hint: Some(
                                "try replacing with a constantly callable function like `sin`"
                                    .to_string(),
                            ),
                        });
                    }
                    Err(BuiltinFnError::IllegalParamCount) => {
                        return Err(ParseErr {
                            ty: ParseErrType::IllegalParamCountBuiltin(f.function),
                            ctx: f.name_tkn,
                            hint: None,
                        });
                    }
                    Err(BuiltinFnError::IllegalParams) => {
                        return Err(ParseErr {
                            ty: ParseErrType::IllegalParams(f.function),
                            ctx: f.name_tkn,
                            hint: None,
                        });
                    }
                    Err(BuiltinFnError::NotImplemented) => {
                        return Err(ParseErr {
                            ty: ParseErrType::CompilerVersionAlpha,
                            ctx: f.name_tkn,
                            hint: None,
                        });
                    }
                    Err(BuiltinFnError::Other(a)) => {
                        return Err(ParseErr {
                            ty: a,
                            ctx: f.name_tkn,
                            hint: None,
                        });
                    }
                };

                Ok(LitExpr {
                    ty: Some(result.ty()),
                    lit: result,
                    lit_tkn: TokCtx::merge(f.name_tkn, f.close_tkn),
                })
            }
            Expr::Access(a) => {
                let literal = self.handle_const_expr(*a.parent, scope)?;

                if let Literal::StructLit { ty, items } = literal.lit {
                    let Type::StructRef(ty) = *ty else {
                        unreachable!()
                    };
                    let Some((_, lit)) = items.into_iter().find(|(name, _)| name == &a.child.val)
                    else {
                        return Err(ParseErr {
                            hint: Some(format!("replace .{} with a different field", a.child.val)),
                            ty: ParseErrType::NoSuchField(ty.debug_name, a.child.val),
                            ctx: a.child.tkn,
                        });
                    };

                    Ok(LitExpr {
                        ty: Some(lit.ty()),
                        lit,
                        lit_tkn: TokCtx::merge(literal.lit_tkn, a.child.tkn),
                    })
                } else if literal.lit.is_swizzleable() {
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
                                ctx: a.child.tkn,
                                hint: Some(format!(
                                    "remove `{}` from swizzle: `{}.{}`",
                                    e, literal.lit_tkn, corrected
                                )),
                            });
                        }
                    };
                    if parts.len() > 4 {
                        let mut new_swizzle = a.child.val.clone();
                        new_swizzle.truncate(4);
                        return Err(ParseErr {
                            ty: ParseErrType::SwizzleTooLong,
                            ctx: a.child.tkn,
                            hint: Some(format!(
                                "remove trailing components from swizzle: `{}.{}`",
                                literal.lit_tkn, new_swizzle
                            )),
                        });
                    }

                    let lit = match literal.lit.swizzle(parts) {
                        Ok(l) => l,
                        Err(e) => {
                            let illegal_component = a.child.val[e..=e]
                                .chars()
                                .next()
                                .expect("this just shouldn't fail");
                            let max_size = literal.lit.max_swizzle_size();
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
                                    literal.lit.ty(),
                                ),
                                ctx: a.child.tkn,
                                hint: Some(format!(
                                    "remove `{}` from swizzle: `{}.{}`",
                                    illegal_component, literal.lit_tkn, corrected
                                )),
                            });
                        }
                    };

                    Ok(LitExpr {
                        ty: Some(lit.ty()),
                        lit,
                        lit_tkn: TokCtx::merge(literal.lit_tkn, a.child.tkn),
                    })
                } else {
                    return Err(ParseErr {
                        ty: ParseErrType::AccessNotAllowed(literal.lit.ty()),
                        ctx: TokCtx::merge(a.dot_tkn, a.child.tkn),
                        hint: Some(format!(
                            "try removing the access expression: `{}`",
                            literal.lit_tkn
                        )),
                    });
                }
            }

            Expr::Variable(v) => {
                let value = scope.borrow().get_symbol(v.ident.symbol);
                let value = value.get_mut();
                let Symbol::Variable(variable) = value else {
                    return Err(ParseErr {
                        ty: ParseErrType::NotAConstant,
                        ctx: v.ident.tkn,
                        hint: Some(format!(
                            "try removing `{}` or replacing with the name of a constant",
                            v.ident.val
                        )),
                    });
                };
                if variable.is_currently_being_visited {
                    return Err(ParseErr {
                        ty: ParseErrType::CyclicalConstant,
                        ctx: v.ident.tkn,
                        hint: Some(format!(
                            "try removing the cyclical constant definition by removing `{}` from the expression",
                            v.ident.val
                        )),
                    });
                }
                if !variable.cnst {
                    return Err(ParseErr {
                        ty: ParseErrType::NotAConstant,
                        ctx: v.ident.tkn,
                        hint: Some(format!(
                            "try removing `{}` or replacing with the name of a constant",
                            v.ident.val
                        )),
                    });
                }
                if variable.constant.is_none() {
                    if let Some(ty) = variable.ty.take() {
                        variable.ty = Some(self.handle_type(ty, &variable.scope)?);
                    }
                    variable.is_currently_being_visited = true;
                    let lit = self.handle_const_expr(
                        variable.init.take().expect("const init must exist"),
                        scope,
                    )?;
                    variable.constant = Some(lit.clone());
                    variable.init = Some(Expr::Literal(lit));
                    variable.is_currently_being_visited = false;

                    if !self.compiler.options.optimization.force_cost_eval {
                        println!(
                            "WARNING: variable `{}` has to be evaluated for type resolution, but experimental const eval is off",
                            v.ident.val
                        )

                        // TODO: emit warning
                    }
                }
                let mut cnst = variable
                    .constant
                    .clone()
                    .expect("const should have been initialized by now");
                cnst.lit_tkn = v.ident.tkn;
                Ok(cnst)
            }
            Expr::Literal(l) => Ok(l),
            Expr::Index(i) => {
                let literal = self.handle_const_expr(*i.array, scope)?;

                let Literal::ArrayLit { items, len, ty } = literal.lit else {
                    return Err(ParseErr {
                        ty: ParseErrType::NotAnArray,
                        ctx: literal.lit_tkn,
                        hint: Some("tuple indexing is only permitted on tuple values".to_string()),
                    });
                };
                let Type::ArrayOf(ty) = *ty else {
                    unreachable!()
                };

                let index_expr = self.handle_const_expr(*i.index, scope)?;
                let index = match index_expr.lit {
                    Literal::UIntLit(u) => u,
                    Literal::IntLit(i) if i >= 0 => i as u32,
                    Literal::IntLit(i) => {
                        return Err(ParseErr {
                            ty: ParseErrType::NegativeArraySize(i),
                            ctx: index_expr.lit_tkn,
                            hint: Some(format!(
                                "try making the array index positive: `{}[{}]`",
                                literal.lit_tkn, -i
                            )),
                        });
                    }
                    Literal::FloatLit(_) | Literal::DoubleLit(_) => {
                        return Err(ParseErr {
                            ty: ParseErrType::IllegalArrayDim(index_expr.lit.ty()),
                            hint: Some(format!(
                                "try casting the size to a uint: `{}[{} as uint]`",
                                literal.lit_tkn, index_expr.lit_tkn
                            )),
                            ctx: index_expr.lit_tkn,
                        });
                    }
                    l => {
                        return Err(ParseErr {
                            ty: ParseErrType::IllegalArrayDim(l.ty()),
                            ctx: index_expr.lit_tkn,
                            hint: Some(format!(
                                "try replacing with a whole positive number: `{}[10]`",
                                literal.lit_tkn
                            )),
                        });
                    }
                };

                if index >= len {
                    return Err(ParseErr {
                        ty: ParseErrType::ArrayIndexOutOfBounds(1u32, len),
                        ctx: index_expr.lit_tkn,
                        hint: Some(format!(
                            "replace out of bounds literal `{}` with a number between `0` and `{}`",
                            index,
                            len - 1
                        )),
                    });
                }

                let item = items[index as usize].clone();
                let ty = *ty.component;

                Ok(LitExpr {
                    lit: item,
                    lit_tkn: TokCtx::merge(literal.lit_tkn, index_expr.lit_tkn),
                    ty: Some(ty),
                })
            }
            Expr::Ternary(t) => {
                let cond = self.handle_const_expr(*t.cond, scope)?;
                let yes = self.handle_const_expr(*t.yes, scope)?;
                let no = self.handle_const_expr(*t.no, scope)?;

                let Literal::BoolLit(cond_val) = cond.lit else {
                    return Err(ParseErr {
                        ty: ParseErrType::TypeError(PrimitiveType::Bool.into(), cond.lit.ty()),
                        ctx: cond.lit_tkn,
                        hint: Some("replace condition of ternary statement with an expression that evaluates to a boolean like `true && (false || true)`".to_string()),
                    });
                };

                let lit = if cond_val { yes.lit } else { no.lit };

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(cond.lit_tkn, no.lit_tkn),
                })
            }
            Expr::TupleAccess(t) => {
                let literal = self.handle_const_expr(*t.tuple, scope)?;

                let Literal::TupleLit { items, ty } = literal.lit else {
                    return Err(ParseErr {
                        ty: ParseErrType::NotATuple,
                        ctx: literal.lit_tkn,
                        hint: Some("tuple indexing is only permitted on tuple values".to_string()),
                    });
                };

                let Type::Tuple(ty) = *ty else { unreachable!() };

                if t.component as usize >= items.len() {
                    return Err(ParseErr {
                        ty: ParseErrType::TupleIndexOutOfBounds(t.component, items.len() as u32),
                        ctx: t.component_tkn,
                        hint: Some(format!(
                            "replace out of bounds literal `{}` with a number between `0` and `{}`",
                            t.component,
                            items.len() - 1
                        )),
                    });
                }

                let item = items[t.component as usize].clone();
                let ty = ty.types[t.component as usize].0.clone();

                Ok(LitExpr {
                    lit: item,
                    lit_tkn: TokCtx::merge(literal.lit_tkn, t.component_tkn),
                    ty: Some(ty),
                })
            }
            Expr::As(a) => {
                let literal = self.handle_const_expr(*a.expr, scope)?;

                let Type::Primitive(to) = a.target_ty else {
                    return Err(ParseErr {
                        ty: ParseErrType::CannotCastToType(a.target_ty),
                        ctx: a.as_tkn,
                        hint: Some(
                            "only primitive types like `int` or `f32` may be used as cast targets"
                                .to_string(),
                        ),
                    });
                };

                let lit_ty = literal.lit.ty();

                let Type::Primitive(from) = lit_ty else {
                    return Err(ParseErr {
                        ty: ParseErrType::CannotCastFromType(lit_ty),
                        ctx: a.as_tkn,
                        hint: Some(
                            "only primitive types like `int` or `f32` may be cast".to_string(),
                        ),
                    });
                };

                if !from.ty.is_castable(to.ty) {
                    let hint = if let Some(middleman) = from.ty.in_between_cast_type(to.ty) {
                        Some(format!(
                            "try adding an in between cast: `{} as {} as {}`",
                            literal.lit_tkn, middleman, to.ty
                        ))
                    } else {
                        None
                    };

                    return Err(ParseErr {
                        ty: ParseErrType::InvalidCast(from.ty, to.ty),
                        ctx: a.as_tkn,
                        hint,
                    });
                }

                let lit = literal.lit.cast_unchecked(to.ty);

                Ok(LitExpr {
                    lit,
                    lit_tkn: TokCtx::merge(literal.lit_tkn, to.tkn.clone()),
                    ty: Some(Type::Primitive(to)),
                })
            }
            Expr::Array(a) => {
                let mut args = Vec::with_capacity(a.args.len());
                let mut ty = None;

                for (arg, _) in a.args {
                    let value = self.handle_const_expr(arg, scope)?;

                    if let Some(ty) = &ty {
                        if ty != &value.lit.ty() {
                            return Err(ParseErr {
                                ty: ParseErrType::ArrayTypeMismatch,
                                ctx: value.lit_tkn,
                                hint: Some(
                                    "replace erroneous type value with a different value"
                                        .to_string(),
                                ),
                            });
                        }
                    } else {
                        ty = Some(value.lit.ty());
                    }

                    args.push(value.lit);
                }

                let ty = ty.unwrap_or(Type::Void);
                let ty = Type::ArrayOf(
                    ArrayType {
                        component: Box::new(ty),
                        brack1_tkn: TokCtx::empty(),
                        dimension: None,
                        evaluated: Some(args.len() as u32),
                        evaluated_tok: None,
                        brack2_tkn: TokCtx::empty(),
                        default_size: None,
                        default_size_tkn: None,
                        default_kw_tkn: None,
                    }
                    .into(),
                );

                Ok(LitExpr {
                    lit: Literal::ArrayLit {
                        len: args.len() as u32,
                        items: args,
                        ty: Box::new(ty.clone()),
                    },
                    lit_tkn: TokCtx::merge(a.open_tkn, a.close_tkn),
                    ty: Some(ty),
                })
            }
            Expr::Tuple(t) => {
                let mut args = Vec::with_capacity(t.args.len());
                let mut types = Vec::with_capacity(t.args.len());

                for (arg, tok) in t.args {
                    let value = self.handle_const_expr(arg, scope)?;

                    types.push((value.lit.ty(), tok));
                    args.push(value.lit);
                }

                let ty = Type::Tuple(TupleDef {
                    paren1_tok: TokCtx::empty(),
                    types,
                    paren2_tok: TokCtx::empty(),
                });

                Ok(LitExpr {
                    lit: Literal::TupleLit {
                        items: args,
                        ty: Box::new(ty.clone()),
                    },
                    lit_tkn: TokCtx::merge(t.open_tkn, t.close_tkn),
                    ty: Some(ty),
                })
            }
            Expr::Construct(c) => {
                let mut args = Vec::with_capacity(c.fields.len());

                let desired_struct_owned = scope.borrow().get_symbol(c.name.symbol);
                let r = desired_struct_owned.get_mut();
                let desired_struct = enum_val_ref_mut!(Symbol, r, Struct);

                if desired_struct.is_currently_being_visited {
                    return Err(ParseErr {
                        ty: ParseErrType::CyclicalConstantInStruct,
                        ctx: TokCtx::merge(c.name.tkn, c.brace2_tkn),
                        hint: Some(format!(
                            "try removing the reference to this constant from the definition of `{}`, or avoid using this struct in the constant",
                            c.name.val
                        )),
                    });
                }

                if desired_struct.resolved_fields.is_none() {
                    let mut resolved_fields = HashMap::new();
                    desired_struct.is_currently_being_visited = true;
                    for field in &desired_struct.fields {
                        let struct_scope = &desired_struct.internal_scope;
                        symbol!((struct_scope => *field) as mut Field, field_sym => {
                            field_sym.ty = self.handle_type(field_sym.ty.clone(), struct_scope)?;
                            resolved_fields.insert(field_sym.name.val.clone(), (field_sym.ty.clone(), *field));
                        });
                    }
                    desired_struct.is_currently_being_visited = false;
                    desired_struct.resolved_fields = Some(resolved_fields);
                }

                let mut remaining_fields = desired_struct
                    .resolved_fields
                    .clone()
                    .expect("resolved struct must have resolved fields");
                let mut existing_fields = HashSet::new();
                drop(desired_struct_owned);

                for (arg, _) in c.fields {
                    let value = self.handle_const_expr(*arg.expr, scope)?;

                    if !existing_fields.insert(arg.name.val.clone()) {
                        return Err(ParseErr {
                            hint: Some(format!("remove `{}: {}`", arg.name.val, value.lit_tkn)),
                            ty: ParseErrType::DuplicateField(c.name.val, arg.name.val),
                            ctx: TokCtx::merge(arg.name.tkn, value.lit_tkn),
                        });
                    }

                    if let Some((expected_type, _)) = remaining_fields.remove(&arg.name.val) {
                        if expected_type != value.lit.ty() {
                            return Err(ParseErr {
                                ty: ParseErrType::TypeError(expected_type, value.lit.ty()),
                                ctx: value.lit_tkn,
                                hint: Some(format!(
                                    "change type of `{}` to `{}`",
                                    arg.name.val,
                                    value.lit.ty()
                                )),
                            });
                        }
                    } else {
                        return Err(ParseErr {
                            hint: Some(format!("remove `{}: {}`", arg.name.val, value.lit_tkn)),
                            ty: ParseErrType::NoSuchField(c.name.val, arg.name.val),
                            ctx: TokCtx::merge(arg.name.tkn, value.lit_tkn),
                        });
                    }

                    args.push((arg.name.val, value.lit));
                }

                if !remaining_fields.is_empty() {
                    let remaining = remaining_fields.into_keys().collect::<Vec<_>>();
                    return Err(ParseErr {
                        ty: ParseErrType::MissingFields(c.name.val, remaining),
                        ctx: c.brace2_tkn,
                        hint: Some("try adding the missing fields to constructor".to_string()),
                    });
                }

                let ty = Type::StructRef(StructRef {
                    sym: c.name.symbol,
                    name_tkn: c.name.tkn,
                    debug_name: c.name.val,
                });

                Ok(LitExpr {
                    lit: Literal::StructLit {
                        items: args,
                        ty: Box::new(ty.clone()),
                    },
                    lit_tkn: TokCtx::merge(c.brace1_tkn, c.brace2_tkn),
                    ty: Some(ty),
                })
            }

            Expr::This(t) => Err(ParseErr {
                ty: ParseErrType::ThisInConst,
                ctx: t.this_tkn,
                hint: None,
            }),
            Expr::Block(b) => Err(ParseErr {
                ty: ParseErrType::BlockInConst,
                ctx: TokCtx::merge(b.open_tkn, b.close_tkn),
                hint: None,
            }),
            Expr::FnCall(f) => Err(ParseErr {
                ty: ParseErrType::FunctionInConst,
                ctx: TokCtx::merge(f.ident.tkn, f.close_tkn),
                hint: None,
            }),
            Expr::AccessFnCall(a) => Err(ParseErr {
                ty: ParseErrType::FunctionInConst,
                ctx: TokCtx::merge(a.ident.tkn, a.close_tkn),
                hint: None,
            }),
            Expr::Constructor(c) => Err(ParseErr {
                ty: ParseErrType::FunctionInConst,
                ctx: TokCtx::merge(c.ident.tkn, c.close_tkn),
                hint: None,
            }),
            Expr::PreFix(p) => Err(ParseErr {
                ty: ParseErrType::ModificationInConst,
                ctx: p.op_tkn,
                hint: None,
            }),
            Expr::PostFix(p) => Err(ParseErr {
                ty: ParseErrType::ModificationInConst,
                ctx: p.op_tkn,
                hint: None,
            }),
            Expr::Assign(a) => {
                // TODO: figure out how to print a nice error
                Err(ParseErr {
                    ty: ParseErrType::ModificationInConst,
                    ctx: a.eq_tkn,
                    hint: Some("Remove assignment from inside const expression".to_string()),
                })
            }
            Expr::Nonuniform(n) => Err(ParseErr {
                ty: ParseErrType::NotAllowed,
                ctx: n.nonuniform_tkn,
                hint: None,
            }),
            Expr::If(i) => Err(ParseErr {
                ty: ParseErrType::CompilerVersionAlpha,
                ctx: i.if_tkn,
                hint: Some(format!(
                    "const if statements and const functions are not supported yet, for now try replacing with a tetrahedron operator: `{} ? ... : ...`",
                    TokCtx::merge(i.l_paren, i.r_paren)
                )),
            }),
        }
    }

    // my very tuff completely unreadable macros generate some trivially obviously useless shit but like who the fuck cares it saves so many lines of code
    #[allow(clippy::unnecessary_cast, unused_comparisons)]
    fn apply_bin_op(
        &mut self,
        lhs: LitExpr,
        op: Operator,
        ctx: TokCtx,
        rhs: LitExpr,
    ) -> parser::Result<LitExpr> {
        macro_rules! single_type_binop {
            (
                $op:literal,
                ($($t1:ident),*),
                ($($t2:ident),*),
                ($($t3:ident),*),
                ($name1:ident, $name2:ident) => $expr:expr
            ) => {
                match (lhs.lit, rhs.lit) {
                    $(
                        (Literal::$t1($name1), Literal::$t1($name2)) => Ok(Literal::$t1($expr)),
                    )*
                    $(
                        (Literal::$t2(a), Literal::$t2(b)) => Ok(Literal::$t2(__inner_map2(a, b, |$name1, $name2| $expr))),
                    )*
                    $(
                        (Literal::$t3(a), Literal::$t3(b)) => Ok(Literal::$t3(__inner_map2(a, b, |a, b| __inner_map2(a, b, |$name1, $name2| $expr)))),
                    )*
                    (a, b) => {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes(a.ty(), b.ty(), op),
                            hint: Some(format!("Try removing the {} operator: `{}`", lhs.lit_tkn, $op)),
                            ctx,
                        })
                    }
                }
            };
        }

        macro_rules! single_type_binop_to_bool {
            (
                ($($t1:ident),*),
                ($name1:ident, $name2:ident) => $expr:expr,
            ) => {{
                let (l, r) = Literal::try_cast(lhs.lit, rhs.lit).map_err(|t| ParseErr {
                    ty: t,
                    hint: Some("Try using types that can be implicitly cast".to_string()),
                    ctx: ctx.clone()
                })?;
                match (l, r) {
                    $(
                        (Literal::$t1($name1), Literal::$t1($name2)) => Ok(Literal::BoolLit($expr)),
                    )*
                    (a, b) => {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes(a.ty(), b.ty(), op),
                            hint: Some(format!("Try removing the {} operator: `{}`", lhs.lit_tkn, op)),
                            ctx,
                        })
                    }
                }
            }};
        }

        macro_rules! shift_type_pattern_binop {
            (
                $op:literal,
                ($a:ident, $b:ident) => $e:expr,
                ($ga:ident, $gb:ident),
                ($($ts:ident),*),
                ($($tma:ident),*),
                ($($tmb:ident => ($($tm:ident),*)),*)
            ) => {
                shift_type_pattern_binop!(
                    @construct $op,
                    ($a, $b) => $e,
                    ($($ts => ($ga, $gb)),*),
                    ($($tma => ($ga, $gb)),*),
                    ($($tmb => ($($tm),*)),*)
                )
            };

            (
                @construct $op:literal,
                ($a:ident, $b:ident) => $e:expr,
                ($($ts:ident => ($($tsa:ident),*)),*),
                ($($tma:ident => ($($tsb:ident),*)),*),
                ($($tmb:ident => ($($tm:ident),*)),*)
            ) => {
                shift_type_pattern_binop!(
                    @build $op,
                    ($a, $b) => $e,
                    ( $($( ($ts, $tsa) ),*),* ),
                    ( $($( ($tma, $tsb) ),*),* ),
                    ( $($( ($tmb, $tm) ),*),* )
                )
            };

            (
                @build $op:literal,
                ($a:ident, $b:ident) => $e:expr,
                ($(($ts:ident, $tsa:ident)),*),
                ($(($tma:ident, $tsb:ident)),*),
                ($(($tmb:ident, $tm:ident)),*)
            ) => {
                match (lhs.lit, rhs.lit) {
                    $(
                        (Literal::$ts($a), Literal::$tsa($b)) => {
                            if $b < 0 {
                                Err(ParseErr {
                                    ty: ParseErrType::NegativeBitShift,
                                    hint: Some(format!("Try making the shift positive: `{} {} -{}`", lhs.lit_tkn, $op, rhs.lit_tkn)),
                                    ctx: rhs.lit_tkn.clone(),
                                })
                            } else {
                                Ok(Literal::$ts($e))
                            }
                        }
                    )*

                    $(
                        (Literal::$tma(a), Literal::$tsb($b)) => {
                            if $b < 0 {
                                Err(ParseErr {
                                    ty: ParseErrType::NegativeBitShift,
                                    hint: Some(format!("Try making the shift positive: `{} {} -{}`", lhs.lit_tkn, $op, rhs.lit_tkn)),
                                    ctx: rhs.lit_tkn.clone(),
                                })
                            } else {
                                Ok(Literal::$tma(a.map(|$a| $e)))
                            }
                        }
                    )*

                    $(
                        (Literal::$tmb(a), Literal::$tm(b)) => {
                            if b.iter().any(|b| *b < 0) {
                                Err(ParseErr {
                                    ty: ParseErrType::NegativeBitShift,
                                    hint: Some(format!("Try making the shift positive: `{} {} -{}`", lhs.lit_tkn, $op, rhs.lit_tkn)),
                                    ctx: rhs.lit_tkn.clone(),
                                })
                            } else {
                                Ok(Literal::$tmb(__inner_map2(a, b, |$a, $b| $e)))
                            }
                        }
                    )*

                    (a, b) => {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes(a.ty(), b.ty(), op),
                            hint: Some(format!("Try removing the {} operator: `{}`", lhs.lit_tkn, $op)),
                            ctx,
                        })
                    }
                }
            };
        }

        macro_rules! multi_type_binop {
            (
                ($($t1:ident),*),
                ($($t2:ident),*),
                ($($t3:ident),*),
                ($($t4:ident),*),
                ($name1:ident, $name2:ident) => $expr:expr
            ) => {{
                let (l, r) = Literal::try_cast(lhs.lit, rhs.lit).map_err(|t| ParseErr {
                    ty: t,
                    hint: Some("Try using types that can be implicitly cast".to_string()),
                    ctx: ctx.clone()
                })?;
                match (l, r) {
                    $(
                        (Literal::$t1($name1), Literal::$t1($name2)) => Ok(Literal::$t1($expr))
                    ),*,
                    $(
                        (Literal::$t2(a), Literal::$t2(b)) => Ok(Literal::$t2(a.into_iter().zip(b.into_iter()).map(|($name1, $name2)| $expr).collect_array::<2>().unwrap()))
                    ),*,
                    $(
                        (Literal::$t3(a), Literal::$t3(b)) => Ok(Literal::$t3(a.into_iter().zip(b.into_iter()).map(|($name1, $name2)| $expr).collect_array::<3>().unwrap()))
                    ),*,
                    $(
                        (Literal::$t4(a), Literal::$t4(b)) => Ok(Literal::$t4(a.into_iter().zip(b.into_iter()).map(|($name1, $name2)| $expr).collect_array::<4>().unwrap()))
                    ),*,

                    $(
                        (Literal::$t2(a), Literal::$t1($name2)) => Ok(Literal::$t2(a.map(|$name1| $expr)))
                    ),*,
                    $(
                        (Literal::$t3(a), Literal::$t1($name2)) => Ok(Literal::$t3(a.map(|$name1| $expr)))
                    ),*,
                    $(
                        (Literal::$t4(a), Literal::$t1($name2)) => Ok(Literal::$t4(a.map(|$name1| $expr)))
                    ),*,

                    $(
                        (Literal::$t1($name1), Literal::$t2(a)) => Ok(Literal::$t2(a.map(|$name2| $expr)))
                    ),*,
                    $(
                        (Literal::$t1($name1), Literal::$t3(a)) => Ok(Literal::$t3(a.map(|$name2| $expr)))
                    ),*,
                    $(
                        (Literal::$t1($name1), Literal::$t4(a)) => Ok(Literal::$t4(a.map(|$name2| $expr)))
                    ),*,
                    (l, r) => Err(ParseErr {
                        ty: ParseErrType::InvalidBinaryOperationForTypes(l.ty(), r.ty(), op),
                        hint: Some(format!("Try using valid types for the `{op}` operator")),
                        ctx,
                    })
                }
            }};
        }

        macro_rules! matrix_add_sub {
            (
                $(
                    ($ty:ident, $cols:literal, $rows:literal)
                ),* $(,)?
                ;
                ($name1:ident, $name2:ident) => $expr:expr
            ) => {
                match (lhs.lit, rhs.lit) {
                    $(
                        (Literal::$ty(a), Literal::$ty(b)) => {
                            let result = a.into_iter()
                                .zip(b.into_iter())
                                .map(|(row_a, row_b)| {
                                    row_a.into_iter()
                                        .zip(row_b.into_iter())
                                        .map(|($name1, $name2)| $expr)
                                        .collect_array::<$cols>()
                                        .unwrap()
                                })
                                .collect_array::<$rows>()
                                .unwrap();

                            Ok(Literal::$ty(result))
                        }
                    )*
                    (l, r) => Err(ParseErr {
                        ty: ParseErrType::InvalidBinaryOperationForTypes(l.ty(), r.ty(), op),
                        hint: Some(format!("Try using valid types for the `{op}` operator")),
                        ctx,
                    }),
                }
            };
        }

        macro_rules! matrix_scalar {
            (
                $lhs:ident $op:tt $rhs:ident,
                ($($scalar:ident),* $(,)?),
                ($($mat:ident),* $(,)?)
            ) => {
                {
                    let (l, r) = Literal::try_cast($lhs, $rhs).map_err(|t| ParseErr {
                        ty: t,
                        hint: Some("Try using types that can be implicitly cast".to_string()),
                        ctx: ctx.clone()
                    })?;

                    match (l, r) {
                        $(
                            (Literal::$mat(a), Literal::$scalar(b)) => Some(Ok(Literal::$mat(a.map(|row| row.map(|c| b $op c))))),
                        )*

                        $(
                            (Literal::$scalar(b), Literal::$mat(a)) => Some(Ok(Literal::$mat(a.map(|row| row.map(|c| b $op c))))),
                        )*
                        _ => None
                    }
                }
            };
        }

        // TODO: check all branches for every implicit cast being covered
        match op {
            Operator::And => {
                let lit = single_type_binop!("&&", (BoolLit), (BVec2, BVec3, BVec4), (), (a, b) => a && b)?;
                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }
            Operator::Or => {
                let lit = single_type_binop!("||", (BoolLit), (BVec2, BVec3, BVec4), (), (a, b) => a || b)?;
                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }

            Operator::BitOr => {
                let lit = single_type_binop!("|", (IntLit, UIntLit, BoolLit), (IVec2, UVec2, BVec2, IVec3, UVec3, BVec3, IVec4, UVec4, BVec4), (), (a, b) => a | b)?;
                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }
            Operator::BitAnd => {
                let lit = single_type_binop!("&", (IntLit, UIntLit, BoolLit), (IVec2, UVec2, BVec2, IVec3, UVec3, BVec3, IVec4, UVec4, BVec4), (), (a, b) => a & b)?;
                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }
            Operator::BitXor => {
                let lit = single_type_binop!("^", (IntLit, UIntLit, BoolLit), (IVec2, UVec2, BVec2, IVec3, UVec3, BVec3, IVec4, UVec4, BVec4), (), (a, b) => a ^ b)?;
                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }

            Operator::Plus => {
                if !lhs.lit.is_matrix() && !rhs.lit.is_matrix() {
                    let lit = multi_type_binop!(
                        (IntLit, UIntLit, FloatLit, DoubleLit),
                        (IVec2, UVec2, Vec2, DVec2),
                        (IVec3, UVec3, Vec3, DVec3),
                        (IVec4, UVec4, Vec4, DVec4),
                        (a, b) => a + b
                    )?;

                    return Ok(LitExpr {
                        ty: Some(lit.ty()),
                        lit,
                        lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                    });
                } else if !lhs.lit.is_matrix() || !rhs.lit.is_matrix() {
                    let lhs_lit = lhs.lit;
                    let rhs_lit = rhs.lit;
                    let lhs_ty = lhs_lit.ty();
                    let rhs_ty = rhs_lit.ty();
                    return if let Some(lit) = matrix_scalar!(
                        lhs_lit + rhs_lit,
                        (
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit,
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit,
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit
                        ),
                        (
                            Mat2, DMat2, Mat3, DMat3, Mat4, DMat4, Mat2x3, DMat2x3, Mat2x4,
                            DMat2x4, Mat3x2, DMat3x2, Mat3x4, DMat3x4, Mat4x2, DMat4x2, Mat4x3,
                            DMat4x3
                        )
                    ) {
                        let lit = lit?;
                        Ok(LitExpr {
                            ty: Some(lit.ty()),
                            lit,
                            lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                        })
                    } else {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes(lhs_ty, rhs_ty, op),
                            hint: Some(format!("Try using valid types for the `{op}` operator")),
                            ctx,
                        })
                    };
                }

                let lit = matrix_add_sub!(
                    (Mat2, 2, 2),
                    (Mat3, 3, 3),
                    (Mat4, 4, 4),

                    (Mat2x3, 2, 3),
                    (Mat2x4, 2, 4),
                    (Mat3x2, 3, 2),
                    (Mat3x4, 3, 4),
                    (Mat4x2, 4, 2),
                    (Mat4x3, 4, 3),

                    (DMat2, 2, 2),
                    (DMat3, 3, 3),
                    (DMat4, 4, 4),

                    (DMat2x3, 2, 3),
                    (DMat2x4, 2, 4),
                    (DMat3x2, 3, 2),
                    (DMat3x4, 3, 4),
                    (DMat4x2, 4, 2),
                    (DMat4x3, 4, 3);

                    (x, y) => x + y
                )?;

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }

            Operator::Minus => {
                if !lhs.lit.is_matrix() && !rhs.lit.is_matrix() {
                    let lit = multi_type_binop!(
                        (IntLit, UIntLit, FloatLit, DoubleLit),
                        (IVec2, UVec2, Vec2, DVec2),
                        (IVec3, UVec3, Vec3, DVec3),
                        (IVec4, UVec4, Vec4, DVec4),
                        (a, b) => a - b
                    )?;

                    return Ok(LitExpr {
                        ty: Some(lit.ty()),
                        lit,
                        lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                    });
                } else if !lhs.lit.is_matrix() || !rhs.lit.is_matrix() {
                    let lhs_lit = lhs.lit;
                    let rhs_lit = rhs.lit;
                    let lhs_ty = lhs_lit.ty();
                    let rhs_ty = rhs_lit.ty();
                    return if let Some(lit) = matrix_scalar!(
                        lhs_lit - rhs_lit,
                        (
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit,
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit,
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit
                        ),
                        (
                            Mat2, DMat2, Mat3, DMat3, Mat4, DMat4, Mat2x3, DMat2x3, Mat2x4,
                            DMat2x4, Mat3x2, DMat3x2, Mat3x4, DMat3x4, Mat4x2, DMat4x2, Mat4x3,
                            DMat4x3
                        )
                    ) {
                        let lit = lit?;
                        Ok(LitExpr {
                            ty: Some(lit.ty()),
                            lit,
                            lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                        })
                    } else {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes(lhs_ty, rhs_ty, op),
                            hint: Some(format!("Try using valid types for the `{op}` operator")),
                            ctx,
                        })
                    };
                }

                let lit = matrix_add_sub!(
                    (Mat2, 2, 2),
                    (Mat3, 3, 3),
                    (Mat4, 4, 4),

                    (Mat2x3, 2, 3),
                    (Mat2x4, 2, 4),
                    (Mat3x2, 3, 2),
                    (Mat3x4, 3, 4),
                    (Mat4x2, 4, 2),
                    (Mat4x3, 4, 3),

                    (DMat2, 2, 2),
                    (DMat3, 3, 3),
                    (DMat4, 4, 4),

                    (DMat2x3, 2, 3),
                    (DMat2x4, 2, 4),
                    (DMat3x2, 3, 2),
                    (DMat3x4, 3, 4),
                    (DMat4x2, 4, 2),
                    (DMat4x3, 4, 3);

                    (x, y) => x - y
                )?;

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }
            Operator::Mul => {
                if !lhs.lit.is_matrix() && !rhs.lit.is_matrix() {
                    let lit = multi_type_binop!(
                        (IntLit, UIntLit, FloatLit, DoubleLit),
                        (IVec2, UVec2, Vec2, DVec2),
                        (IVec3, UVec3, Vec3, DVec3),
                        (IVec4, UVec4, Vec4, DVec4),
                        (a, b) => a * b
                    )?;

                    return Ok(LitExpr {
                        ty: Some(lit.ty()),
                        lit,
                        lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                    });
                }

                let lhs_ty = lhs.lit.ty();
                let rhs_ty = rhs.lit.ty();

                macro_rules! matrix_matrix_multiplication {
                    (
                        $(
                            ($lhs:ident, $rhs:ident, $lr:literal, $n:literal, $rc:literal, $out:ident)
                        ),*$(,)?
                    ) => {
                        match (lhs.lit, rhs.lit) {
                            $(
                                (Literal::$lhs(l), Literal::$rhs(r)) => {
                                    let mut result = [[0.0; $rc]; $lr];
                                    for row in 0..$lr {
                                        for col in 0..$rc {
                                            for idx in 0..$n {
                                                result[row][col] += l[row][idx] * r[idx][col];
                                            }
                                        }
                                    }
                                    Some(Ok(Literal::$out(result)))
                                }
                            )*
                            _ => None
                        }
                    };
                }

                macro_rules! matrix_vector_multiplication {
                    (
                        $(
                            ($lhs_vec:ident, $rhs_mat:ident, $n1:literal, $rc:literal, $out1:ident)
                        ),*;

                        $(
                            ($lhs_mat:ident, $rhs_vec:ident, $lr:literal, $n2:literal, $out2:ident)
                        ),*;

                        ($lhs:ident, $rhs:ident) => $code:block
                    ) => {
                        match (lhs.lit, rhs.lit) {
                            $(
                                (Literal::$lhs_vec(l), Literal::$rhs_mat(r)) => {
                                    let mut result = [0.0; $rc];
                                    for col in 0..$rc {
                                        for idx in 0..$n1 {
                                            result[col] += l[idx] * r[idx][col];
                                        }
                                    }
                                    Some(Ok(Literal::$out1(result)))
                                }
                            )*

                            $(
                                (Literal::$lhs_mat(l), Literal::$rhs_vec(r)) => {
                                    let mut result = [0.0; $lr];
                                    for row in 0..$lr {
                                        for idx in 0..$n2 {
                                            result[row] += l[row][idx] * r[idx];
                                        }
                                    }
                                    Some(Ok(Literal::$out2(result)))
                                }
                            )*

                            ($lhs, $rhs) => $code
                        }
                    };
                }

                let mut lit: Option<parser::Result<Literal>> = None;

                // TODO: self-explanatory
                if lhs.lit.is_matrix() && rhs.lit.is_matrix() {
                    // Cmxn * Cnxp = Cmxp
                    lit = matrix_matrix_multiplication!(
                        (Mat2, Mat2, 2, 2, 2, Mat2),
                        (Mat2, Mat3x2, 2, 2, 3, Mat3x2),
                        (Mat2, Mat4x2, 2, 2, 4, Mat4x2),
                        (Mat3x2, Mat2x3, 2, 3, 2, Mat2),
                        (Mat3x2, Mat3, 2, 3, 3, Mat3x2),
                        (Mat3x2, Mat4x3, 2, 3, 4, Mat4x2),
                        (Mat4x2, Mat2x4, 2, 4, 2, Mat2),
                        (Mat4x2, Mat3x4, 2, 4, 3, Mat3x2),
                        (Mat4x2, Mat4, 2, 4, 4, Mat4x2),
                        (Mat2x3, Mat2, 3, 2, 2, Mat2x3),
                        (Mat2x3, Mat3x2, 3, 2, 3, Mat3),
                        (Mat2x3, Mat4x2, 3, 2, 4, Mat4x3),
                        (Mat3, Mat2x3, 3, 3, 2, Mat2x3),
                        (Mat3, Mat3, 3, 3, 3, Mat3),
                        (Mat3, Mat4x3, 3, 3, 4, Mat4x3),
                        (Mat4x3, Mat2x4, 3, 4, 2, Mat2x3),
                        (Mat4x3, Mat3x4, 3, 4, 3, Mat3),
                        (Mat4x3, Mat4, 3, 4, 4, Mat4x3),
                        (Mat2x4, Mat2, 4, 2, 2, Mat2x4),
                        (Mat2x4, Mat3x2, 4, 2, 3, Mat3x4),
                        (Mat2x4, Mat4x2, 4, 2, 4, Mat4),
                        (Mat3x4, Mat2x3, 4, 3, 2, Mat2x4),
                        (Mat3x4, Mat3, 4, 3, 3, Mat3x4),
                        (Mat3x4, Mat4x3, 4, 3, 4, Mat4),
                        (Mat4, Mat2x4, 4, 4, 2, Mat2x4),
                        (Mat4, Mat3x4, 4, 4, 3, Mat3x4),
                        (Mat4, Mat4, 4, 4, 4, Mat4),
                        (DMat2, DMat2, 2, 2, 2, DMat2),
                        (DMat2, DMat3x2, 2, 2, 3, DMat3x2),
                        (DMat2, DMat4x2, 2, 2, 4, DMat4x2),
                        (DMat3x2, DMat2x3, 2, 3, 2, DMat2),
                        (DMat3x2, DMat3, 2, 3, 3, DMat3x2),
                        (DMat3x2, DMat4x3, 2, 3, 4, DMat4x2),
                        (DMat4x2, DMat2x4, 2, 4, 2, DMat2),
                        (DMat4x2, DMat3x4, 2, 4, 3, DMat3x2),
                        (DMat4x2, DMat4, 2, 4, 4, DMat4x2),
                        (DMat2x3, DMat2, 3, 2, 2, DMat2x3),
                        (DMat2x3, DMat3x2, 3, 2, 3, DMat3),
                        (DMat2x3, DMat4x2, 3, 2, 4, DMat4x3),
                        (DMat3, DMat2x3, 3, 3, 2, DMat2x3),
                        (DMat3, DMat3, 3, 3, 3, DMat3),
                        (DMat3, DMat4x3, 3, 3, 4, DMat4x3),
                        (DMat4x3, DMat2x4, 3, 4, 2, DMat2x3),
                        (DMat4x3, DMat3x4, 3, 4, 3, DMat3),
                        (DMat4x3, DMat4, 3, 4, 4, DMat4x3),
                        (DMat2x4, DMat2, 4, 2, 2, DMat2x4),
                        (DMat2x4, DMat3x2, 4, 2, 3, DMat3x4),
                        (DMat2x4, DMat4x2, 4, 2, 4, DMat4),
                        (DMat3x4, DMat2x3, 4, 3, 2, DMat2x4),
                        (DMat3x4, DMat3, 4, 3, 3, DMat3x4),
                        (DMat3x4, DMat4x3, 4, 3, 4, DMat4),
                        (DMat4, DMat2x4, 4, 4, 2, DMat2x4),
                        (DMat4, DMat3x4, 4, 4, 3, DMat3x4),
                        (DMat4, DMat4, 4, 4, 4, DMat4)
                    );
                } else {
                    lit = matrix_vector_multiplication!(
                        (Vec2, Mat2,   2, 2, Vec2),
                        (Vec2, Mat3x2, 2, 3, Vec3),
                        (Vec2, Mat4x2, 2, 4, Vec4),

                        (Vec3, Mat2x3, 3, 2, Vec2),
                        (Vec3, Mat3,   3, 3, Vec3),
                        (Vec3, Mat4x3, 3, 4, Vec4),

                        (Vec4, Mat2x4, 4, 2, Vec2),
                        (Vec4, Mat3x4, 4, 3, Vec3),
                        (Vec4, Mat4,   4, 4, Vec4),

                        (DVec2, DMat2,   2, 2, DVec2),
                        (DVec2, DMat3x2, 2, 3, DVec3),
                        (DVec2, DMat4x2, 2, 4, DVec4),

                        (DVec3, DMat2x3, 3, 2, DVec2),
                        (DVec3, DMat3,   3, 3, DVec3),
                        (DVec3, DMat4x3, 3, 4, DVec4),

                        (DVec4, DMat2x4, 4, 2, DVec2),
                        (DVec4, DMat3x4, 4, 3, DVec3),
                        (DVec4, DMat4,   4, 4, DVec4);

                        (Mat2,   Vec2, 2, 2, Vec2),
                        (Mat2x3, Vec2, 3, 2, Vec3),
                        (Mat2x4, Vec2, 4, 2, Vec4),

                        (Mat3x2, Vec3, 2, 3, Vec2),
                        (Mat3,   Vec3, 3, 3, Vec3),
                        (Mat3x4, Vec3, 4, 3, Vec4),

                        (Mat4x2, Vec4, 2, 4, Vec2),
                        (Mat4x3, Vec4, 3, 4, Vec3),
                        (Mat4,   Vec4, 4, 4, Vec4),

                        (DMat2,   DVec2, 2, 2, DVec2),
                        (DMat2x3, DVec2, 3, 2, DVec3),
                        (DMat2x4, DVec2, 4, 2, DVec4),

                        (DMat3x2, DVec3, 2, 3, DVec2),
                        (DMat3,   DVec3, 3, 3, DVec3),
                        (DMat3x4, DVec3, 4, 3, DVec4),

                        (DMat4x2, DVec4, 2, 4, DVec2),
                        (DMat4x3, DVec4, 3, 4, DVec3),
                        (DMat4,   DVec4, 4, 4, DVec4);

                        (lhs, rhs) => {matrix_scalar!(lhs * rhs,
                            (FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit),
                            (Mat2, DMat2, Mat3, DMat3, Mat4, DMat4, Mat2x3, DMat2x3, Mat2x4, DMat2x4, Mat3x2, DMat3x2, Mat3x4, DMat3x4, Mat4x2, DMat4x2, Mat4x3, DMat4x3)
                        )}
                    );
                }

                if let Some(lit) = lit {
                    let lit = lit?;
                    Ok(LitExpr {
                        ty: Some(lit.ty()),
                        lit,
                        lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                    })
                } else {
                    Err(ParseErr {
                        ty: ParseErrType::InvalidBinaryOperationForTypes(lhs_ty, rhs_ty, op),
                        hint: Some(format!("Try using valid types for the `{op}` operator")),
                        ctx,
                    })
                }
            }
            Operator::Div => {
                if !lhs.lit.is_matrix() && !rhs.lit.is_matrix() {
                    let lit = multi_type_binop!(
                        (IntLit, UIntLit, FloatLit, DoubleLit),
                        (IVec2, UVec2, Vec2, DVec2),
                        (IVec3, UVec3, Vec3, DVec3),
                        (IVec4, UVec4, Vec4, DVec4),
                        (a, b) => a / b
                    )?;

                    return Ok(LitExpr {
                        ty: Some(lit.ty()),
                        lit,
                        lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                    });
                } else if !lhs.lit.is_matrix() || !rhs.lit.is_matrix() {
                    let lhs_lit = lhs.lit;
                    let rhs_lit = rhs.lit;
                    let lhs_ty = lhs_lit.ty();
                    let rhs_ty = rhs_lit.ty();
                    return if let Some(lit) = matrix_scalar!(
                        lhs_lit / rhs_lit,
                        (
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit,
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit,
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit
                        ),
                        (
                            Mat2, DMat2, Mat3, DMat3, Mat4, DMat4, Mat2x3, DMat2x3, Mat2x4,
                            DMat2x4, Mat3x2, DMat3x2, Mat3x4, DMat3x4, Mat4x2, DMat4x2, Mat4x3,
                            DMat4x3
                        )
                    ) {
                        let lit = lit?;
                        Ok(LitExpr {
                            ty: Some(lit.ty()),
                            lit,
                            lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                        })
                    } else {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes(lhs_ty, rhs_ty, op),
                            hint: Some(format!("Try using valid types for the `{op}` operator")),
                            ctx,
                        })
                    };
                }

                Err(ParseErr {
                    ty: ParseErrType::InvalidBinaryOperationForTypes(
                        lhs.lit.ty(),
                        rhs.lit.ty(),
                        op,
                    ),
                    hint: Some(format!("Try using valid types for the `{op}` operator")),
                    ctx,
                })
            }
            Operator::Modulo => {
                if !lhs.lit.is_matrix() && !rhs.lit.is_matrix() {
                    let lit = multi_type_binop!(
                        (IntLit, UIntLit),
                        (IVec2, UVec2),
                        (IVec3, UVec3),
                        (IVec4, UVec4),
                        (a, b) => a % b
                    )?;

                    return Ok(LitExpr {
                        ty: Some(lit.ty()),
                        lit,
                        lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                    });
                } else if !lhs.lit.is_matrix() || !rhs.lit.is_matrix() {
                    let lhs_lit = lhs.lit;
                    let rhs_lit = rhs.lit;
                    let lhs_ty = lhs_lit.ty();
                    let rhs_ty = rhs_lit.ty();
                    return if let Some(lit) = matrix_scalar!(
                        lhs_lit % rhs_lit,
                        (
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit,
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit,
                            FloatLit, DoubleLit, FloatLit, DoubleLit, FloatLit, DoubleLit
                        ),
                        (
                            Mat2, DMat2, Mat3, DMat3, Mat4, DMat4, Mat2x3, DMat2x3, Mat2x4,
                            DMat2x4, Mat3x2, DMat3x2, Mat3x4, DMat3x4, Mat4x2, DMat4x2, Mat4x3,
                            DMat4x3
                        )
                    ) {
                        let lit = lit?;
                        Ok(LitExpr {
                            ty: Some(lit.ty()),
                            lit,
                            lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                        })
                    } else {
                        Err(ParseErr {
                            ty: ParseErrType::InvalidBinaryOperationForTypes(lhs_ty, rhs_ty, op),
                            hint: Some(format!("Try using valid types for the `{op}` operator")),
                            ctx,
                        })
                    };
                }

                Err(ParseErr {
                    ty: ParseErrType::InvalidBinaryOperationForTypes(
                        lhs.lit.ty(),
                        rhs.lit.ty(),
                        op,
                    ),
                    hint: Some(format!("Try using valid types for the `{op}` operator")),
                    ctx,
                })
            }

            Operator::Greater => {
                let lit = single_type_binop_to_bool!(
                    (IntLit, UIntLit, FloatLit, DoubleLit),
                    (a, b) => a > b,
                )?;
                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }
            Operator::GreaterEq => {
                let lit = single_type_binop_to_bool!(
                    (IntLit, UIntLit, FloatLit, DoubleLit),
                    (a, b) => a >= b,
                )?;
                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }
            Operator::Less => {
                let lit = single_type_binop_to_bool!(
                    (IntLit, UIntLit, FloatLit, DoubleLit),
                    (a, b) => a < b,
                )?;
                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }
            Operator::LessEq => {
                let lit = single_type_binop_to_bool!(
                    (IntLit, UIntLit, FloatLit, DoubleLit),
                    (a, b) => a <= b,
                )?;
                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }

            op if matches!(op, Operator::EqEq | Operator::Neq) => {
                let lit = if lhs.lit.primitive_ty().is_some() {
                    let (lhs, rhs) = Literal::try_cast(lhs.lit, rhs.lit).map_err(|t| ParseErr {
                        ty: t,
                        hint: Some("Try using types that can be implicitly cast".to_string()),
                        ctx: ctx.clone(),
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

            Operator::Lsh => {
                let lit = shift_type_pattern_binop!(
                    "<<",
                    (a, b) => a.unsigned_shl(b as u32),
                    (IntLit, UIntLit),
                    (IntLit, UIntLit),
                    (IVec2, UVec2, IVec3, UVec3, IVec4, UVec4),
                    (
                        IVec2 => (IVec2, UVec2),
                        UVec2 => (IVec2, UVec2),
                        IVec3 => (IVec3, UVec3),
                        UVec3 => (IVec3, UVec3),
                        IVec4 => (IVec4, UVec4),
                        UVec4 => (IVec4, UVec4)
                    )
                )?;

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }
            Operator::Rsh => {
                let lit = shift_type_pattern_binop!(
                    ">>",
                    (a, b) => a.signed_shr(b as u32),
                    (IntLit, UIntLit),
                    (IntLit, UIntLit),
                    (IVec2, UVec2, IVec3, UVec3, IVec4, UVec4),
                    (
                        IVec2 => (IVec2, UVec2),
                        UVec2 => (IVec2, UVec2),
                        IVec3 => (IVec3, UVec3),
                        UVec3 => (IVec3, UVec3),
                        IVec4 => (IVec4, UVec4),
                        UVec4 => (IVec4, UVec4)
                    )
                )?;

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }
            Operator::LogicalRsh => {
                let lit = shift_type_pattern_binop!(
                    ">>>",
                    (a, b) => a.unsigned_shr(b as u32),
                    (IntLit, UIntLit),
                    (IntLit, UIntLit),
                    (IVec2, UVec2, IVec3, UVec3, IVec4, UVec4),
                    (
                        IVec2 => (IVec2, UVec2),
                        UVec2 => (IVec2, UVec2),
                        IVec3 => (IVec3, UVec3),
                        UVec3 => (IVec3, UVec3),
                        IVec4 => (IVec4, UVec4),
                        UVec4 => (IVec4, UVec4)
                    )
                )?;

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                })
            }

            // TODO: legit jiust rewrite altoegther
            Operator::Merge => {
                if let Literal::TupleLit { mut items, ty } = lhs.lit {
                    let Type::Tuple(mut t) = *ty else {
                        critical_error!();
                    };

                    if let Literal::TupleLit {
                        items: items2,
                        ty: ty2,
                    } = rhs.lit
                    {
                        let Type::Tuple(t2) = *ty2 else {
                            critical_error!();
                        };

                        for ty in t2.types {
                            t.types.push(ty);
                        }

                        for item in items2 {
                            items.push(item);
                        }

                        let ty = Type::Tuple(t);

                        Ok(LitExpr {
                            lit: Literal::TupleLit {
                                items,
                                ty: Box::new(ty.clone()),
                            },
                            lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                            ty: Some(ty),
                        })
                    } else {
                        t.types.push((rhs.lit.ty(), None));

                        items.push(rhs.lit);

                        let ty = Type::Tuple(t);

                        Ok(LitExpr {
                            lit: Literal::TupleLit {
                                items,
                                ty: Box::new(ty.clone()),
                            },
                            lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                            ty: Some(ty),
                        })
                    }
                } else if let Literal::TupleLit { mut items, ty } = rhs.lit {
                    let Type::Tuple(mut t) = *ty else {
                        critical_error!();
                    };

                    t.types.insert(0, (lhs.lit.ty(), None));

                    items.insert(0, lhs.lit);

                    let ty = Type::Tuple(t);

                    Ok(LitExpr {
                        lit: Literal::TupleLit {
                            items,
                            ty: Box::new(ty.clone()),
                        },
                        lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                        ty: Some(ty),
                    })
                } else {
                    // TODO: stricter type checks
                    let err = ParseErr {
                        ty: ParseErrType::InvalidBinaryOperationForTypes(lhs.lit.ty(), rhs.lit.ty(), Operator::Merge),
                        ctx: ctx.clone(),
                        hint: Some("the merge operator can only be applied to tuples and scalar/vector types".to_string()),
                    };

                    let lhs_size = lhs.lit.single_vec_size().ok_or(err.clone())?;
                    let rhs_size = rhs.lit.single_vec_size().ok_or(err)?;
                    let resolved_size = lhs_size + rhs_size;

                    if resolved_size > 4 {
                        return Err(ParseErr {
                            ty: ParseErrType::MergeOutOfBounds,
                            ctx,
                            hint: None,
                        });
                    }

                    let lhs_ty = lhs.lit.primitive_ty().unwrap();
                    let rhs_ty = rhs.lit.primitive_ty().unwrap();

                    let resolved_ty = if lhs_size == 1 && rhs_size > 1 {
                        rhs_ty
                    } else if rhs_size == 1 && lhs_size > 1 {
                        lhs_ty
                    } else if lhs_ty == rhs_ty {
                        lhs_ty
                    } else {
                        // TODO: better hint
                        return Err(ParseErr {
                            ty: ParseErrType::MergeCannotDeduceType,
                            ctx,
                            hint: Some("consider casting one of the two parameters to the primitive type of the other".to_string()),
                        });
                    };

                    macro_rules! merge_primitive {
                        (
                            @getcast $val:expr, $ty:ty
                        ) => {
                            match $val {
                                Literal::FloatLit(v) => v as $ty,
                                Literal::IntLit(v) => v as $ty,
                                Literal::BoolLit(v) => v as i32 as $ty,
                                Literal::DoubleLit(v) => v as $ty,
                                Literal::UIntLit(v) => v as $ty,
                                _ => unreachable!(),
                            }
                        };

                        (
                            @getbool $val:expr
                        ) => {
                            match $val {
                                Literal::FloatLit(v) => v != 0.0,
                                Literal::IntLit(v) => v != 0,
                                Literal::BoolLit(v) => v,
                                Literal::DoubleLit(v) => v != 0.0,
                                Literal::UIntLit(v) => v != 0,
                                _ => unreachable!(),
                            }
                        };

                        (
                            $(($ty:ident => $cast:ty, ($t2:ident, $t3:ident, $t4:ident))),*
                        ) => {
                            match resolved_ty {
                                $(
                                    PrimitivePrimitiveType::$ty => {
                                        match resolved_size {
                                            2 => {
                                                let a = merge_primitive!(@getcast lhs.lit, $cast);
                                                let b = merge_primitive!(@getcast rhs.lit, $cast);
                                                Literal::$t2([a, b])
                                            }
                                            3 if lhs_size == 1 => {
                                                let a = merge_primitive!(@getcast lhs.lit, $cast);
                                                let Literal::$t2(b) = rhs.lit else { unreachable!() };
                                                Literal::$t3([a, b[0], b[1]])
                                            }
                                            3 if rhs_size == 1 => {
                                                let Literal::$t2(a) = lhs.lit else { unreachable!() };
                                                let b = merge_primitive!(@getcast rhs.lit, $cast);
                                                Literal::$t3([a[0], a[1], b])
                                            }
                                            4 if lhs_size == 1 => {
                                                let a = merge_primitive!(@getcast lhs.lit, $cast);
                                                let Literal::$t3(b) = rhs.lit else { unreachable!() };
                                                Literal::$t4([a, b[0], b[1], b[2]])
                                            }
                                            4 if rhs_size == 1 => {
                                                let Literal::$t3(a) = lhs.lit else { unreachable!() };
                                                let b = merge_primitive!(@getcast rhs.lit, $cast);
                                                Literal::$t4([a[0], a[1], a[2], b])
                                            }
                                            4 => {
                                                let Literal::$t2(a) = lhs.lit else { unreachable!() };
                                                let Literal::$t2(b) = rhs.lit else { unreachable!() };
                                                Literal::$t4([a[0], a[1], b[0], b[1]])
                                            }
                                            _ => unreachable!()
                                        }
                                    }
                                )*
                                PrimitivePrimitiveType::Bool => {
                                        match resolved_size {
                                            2 => {
                                                let a = merge_primitive!(@getbool lhs.lit);
                                                let b = merge_primitive!(@getbool rhs.lit);
                                                Literal::BVec2([a, b])
                                            }
                                            3 if lhs_size == 1 => {
                                                let a = merge_primitive!(@getbool lhs.lit);
                                                let Literal::BVec2(b) = rhs.lit else { unreachable!() };
                                                Literal::BVec3([a, b[0], b[1]])
                                            }
                                            3 if rhs_size == 1 => {
                                                let Literal::BVec2(a) = lhs.lit else { unreachable!() };
                                                let b = merge_primitive!(@getbool rhs.lit);
                                                Literal::BVec3([a[0], a[1], b])
                                            }
                                            4 if lhs_size == 1 => {
                                                let a = merge_primitive!(@getbool lhs.lit);
                                                let Literal::BVec3(b) = rhs.lit else { unreachable!() };
                                                Literal::BVec4([a, b[0], b[1], b[2]])
                                            }
                                            4 if rhs_size == 1 => {
                                                let Literal::BVec3(a) = lhs.lit else { unreachable!() };
                                                let b = merge_primitive!(@getbool rhs.lit);
                                                Literal::BVec4([a[0], a[1], a[2], b])
                                            }
                                            4 => {
                                                let Literal::BVec2(a) = lhs.lit else { unreachable!() };
                                                let Literal::BVec2(b) = rhs.lit else { unreachable!() };
                                                Literal::BVec4([a[0], a[1], b[0], b[1]])
                                            }
                                            _ => unreachable!()
                                        }
                                    }
                            }
                        };
                    }

                    let lit = merge_primitive!(
                        (F32 => f32, (Vec2, Vec3, Vec4)),
                        (F64 => f64, (DVec2, DVec3, DVec4)),
                        (Int => i32, (IVec2, IVec3, IVec4)),
                        (UInt => u32, (UVec2, UVec3, UVec4))
                    );

                    Ok(LitExpr {
                        ty: Some(lit.ty()),
                        lit,
                        lit_tkn: TokCtx::merge(lhs.lit_tkn, rhs.lit_tkn),
                    })
                }
            }

            op => unreachable!("parser generated binop for {}", op),
        }
    }

    fn apply_un_op(&mut self, lhs: LitExpr, op: Operator, ctx: TokCtx) -> parser::Result<LitExpr> {
        macro_rules! unary_op {
            (
                ($opname:literal, $op:literal),
                ($($t1:ident),*),
                ($($t2:ident),*),
                ($($t3:ident),*),
                $name:ident => $expr:expr
            ) => {
                match lhs.lit {
                    $(
                    Literal::$t1($name) => Ok(Literal::$t1($expr))
                    ),*,
                    $(
                    Literal::$t2(a) => Ok(Literal::$t2(a.map(|$name| $expr)))
                    ),*,
                    $(
                    Literal::$t3(a) => Ok(Literal::$t3(a.map(|b| b.map(|$name| $expr)))),
                    )*
                    l => {
                        let (_, mut hist, data, _) = lhs.lit_tkn.get_parts();
                        let future = lhs.lit_tkn.get_future_line();
                        hist.pop();
                        Err(ParseErr {
                            ty: ParseErrType::IllegalUnaryType(l.ty(), $opname),
                            ctx: lhs.lit_tkn.clone(),
                            hint: Some(format!("Try removing the {} operator: `{hist}{data}{future}`", $op)),
                        })
                    }
                }
            };
        }

        match op {
            Operator::Minus => {
                let lit = unary_op!(
                    ("minus", "-"),
                    (IntLit, FloatLit, DoubleLit),
                    (Vec2, IVec2, DVec2, Vec3, IVec3, DVec3, Vec4, IVec4, DVec4),
                    (Mat2, Mat3, Mat4, Mat2x3, Mat2x4, Mat3x2, Mat3x4, Mat4x2, Mat4x3, DMat2, DMat3, DMat4, DMat2x3, DMat2x4, DMat3x2, DMat3x4, DMat4x2, DMat4x3),
                    i => -i
                )?;

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(ctx, lhs.lit_tkn),
                })
            }
            Operator::BitNegate => {
                let lit = unary_op!(("bitwise not", "~"), (IntLit, UIntLit), (IVec2, UVec2, IVec3, UVec3, IVec4, UVec4), (), i => i.reverse_bits())?;

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(ctx, lhs.lit_tkn),
                })
            }
            Operator::Not => {
                let lit = unary_op!(("not", "!"), (BoolLit), (BVec2, BVec3, BVec4), (), i => !i)?;

                Ok(LitExpr {
                    ty: Some(lit.ty()),
                    lit,
                    lit_tkn: TokCtx::merge(ctx, lhs.lit_tkn),
                })
            }
            op => unreachable!("parser generated unary expr with illegal operator '{}'", op),
        }
    }
}

impl Literal {
    // WARNING GASP ALARM: unchecked cuz checks yield errors which need more context
    #[allow(trivial_casts, clippy::unnecessary_cast)]
    pub fn cast_unchecked(self, target: PrimitiveType) -> Literal {
        macro_rules! cast_d0 {
            ($v:ident, $(($ty:ident, $ty2:ident => $target:ty)),*$(;$bty:ident)?) => {
                match target {
                    $(
                        PrimitiveType::$ty => Literal::$ty2($v as $target),
                    )*
                    $(
                        PrimitiveType::$bty => Literal::BoolLit($v != 0),
                    )?
                    _ => unreachable!()
                }
            };
        }

        macro_rules! cast_d1 {
            ($v:ident, $(($ty:ident => $target:ty)),*$(;$bty:ident)?) => {
                match target {
                    $(
                        PrimitiveType::$ty => Literal::$ty($v.map(|a| a as $target)),
                    )*
                    $(
                        PrimitiveType::$bty => Literal::$bty($v.map(|a| a != 0)),
                    )?
                    _ => unreachable!()
                }
            };
        }

        macro_rules! cast_d2 {
            ($v:ident, $ty1:ident, $ty2:ident) => {
                match target {
                    PrimitiveType::$ty1 => Literal::$ty1($v.map(|a| a.map(|b| b as f32))),
                    PrimitiveType::$ty2 => Literal::$ty2($v.map(|a| a.map(|b| b as f64))),
                    _ => unreachable!(),
                }
            };
        }

        match self {
            Literal::BoolLit(v) => {
                cast_d0!(v, (Int, IntLit => i32), (UInt, UIntLit => u32), (Bool, BoolLit => bool))
            }
            Literal::IntLit(v) => {
                cast_d0!(v, (Int, IntLit => i32), (UInt, UIntLit => u32), (F32, FloatLit => f32), (F64, DoubleLit => f64); Bool)
            }
            Literal::UIntLit(v) => {
                cast_d0!(v, (Int, IntLit => i32), (UInt, UIntLit => u32), (F32, FloatLit => f32), (F64, DoubleLit => f64); Bool)
            }
            Literal::FloatLit(v) => {
                cast_d0!(v, (Int, IntLit => i32), (UInt, UIntLit => u32), (F32, FloatLit => f32), (F64, DoubleLit => f64))
            }
            Literal::DoubleLit(v) => {
                cast_d0!(v, (Int, IntLit => i32), (UInt, UIntLit => u32), (F32, FloatLit => f32), (F64, DoubleLit => f64))
            }

            Literal::Vec2(v) => {
                cast_d1!(v, (Vec2 => f32), (DVec2 => f64), (IVec2 => i32), (UVec2 => u32))
            }
            Literal::Vec3(v) => {
                cast_d1!(v, (Vec3 => f32), (DVec3 => f64), (IVec3 => i32), (UVec3 => u32))
            }
            Literal::Vec4(v) => {
                cast_d1!(v, (Vec4 => f32), (DVec4 => f64), (IVec4 => i32), (UVec4 => u32))
            }
            Literal::DVec2(v) => {
                cast_d1!(v, (Vec2 => f32), (DVec2 => f64), (IVec2 => i32), (UVec2 => u32))
            }
            Literal::DVec3(v) => {
                cast_d1!(v, (Vec3 => f32), (DVec3 => f64), (IVec3 => i32), (UVec3 => u32))
            }
            Literal::DVec4(v) => {
                cast_d1!(v, (Vec4 => f32), (DVec4 => f64), (IVec4 => i32), (UVec4 => u32))
            }

            Literal::IVec2(v) => {
                cast_d1!(v, (Vec2 => f32), (DVec2 => f64), (IVec2 => i32), (UVec2 => u32); BVec2)
            }
            Literal::IVec3(v) => {
                cast_d1!(v, (Vec3 => f32), (DVec3 => f64), (IVec3 => i32), (UVec3 => u32); BVec3)
            }
            Literal::IVec4(v) => {
                cast_d1!(v, (Vec4 => f32), (DVec4 => f64), (IVec4 => i32), (UVec4 => u32); BVec4)
            }
            Literal::UVec2(v) => {
                cast_d1!(v, (Vec2 => f32), (DVec2 => f64), (IVec2 => i32), (UVec2 => u32); BVec2)
            }
            Literal::UVec3(v) => {
                cast_d1!(v, (Vec3 => f32), (DVec3 => f64), (IVec3 => i32), (UVec3 => u32); BVec3)
            }
            Literal::UVec4(v) => {
                cast_d1!(v, (Vec4 => f32), (DVec4 => f64), (IVec4 => i32), (UVec4 => u32); BVec4)
            }
            Literal::BVec2(v) => cast_d1!(v, (IVec2 => i32), (UVec2 => u32), (BVec2 => bool)),
            Literal::BVec3(v) => cast_d1!(v, (IVec3 => i32), (UVec3 => u32), (BVec3 => bool)),
            Literal::BVec4(v) => cast_d1!(v, (IVec4 => i32), (UVec4 => u32), (BVec4 => bool)),

            Literal::Mat2(v) => cast_d2!(v, Mat2, DMat2),
            Literal::Mat3(v) => cast_d2!(v, Mat3, DMat3),
            Literal::Mat4(v) => cast_d2!(v, Mat4, DMat4),
            Literal::Mat2x3(v) => cast_d2!(v, Mat2x3, DMat2x3),
            Literal::Mat2x4(v) => cast_d2!(v, Mat2x4, DMat2x4),
            Literal::Mat3x2(v) => cast_d2!(v, Mat3x2, DMat3x2),
            Literal::Mat3x4(v) => cast_d2!(v, Mat3x4, DMat3x4),
            Literal::Mat4x2(v) => cast_d2!(v, Mat4x2, DMat4x2),
            Literal::Mat4x3(v) => cast_d2!(v, Mat4x3, DMat4x3),
            Literal::DMat2(v) => cast_d2!(v, Mat2, DMat2),
            Literal::DMat3(v) => cast_d2!(v, Mat3, DMat3),
            Literal::DMat4(v) => cast_d2!(v, Mat4, DMat4),
            Literal::DMat2x3(v) => cast_d2!(v, Mat2x3, DMat2x3),
            Literal::DMat2x4(v) => cast_d2!(v, Mat2x4, DMat2x4),
            Literal::DMat3x2(v) => cast_d2!(v, Mat3x2, DMat3x2),
            Literal::DMat3x4(v) => cast_d2!(v, Mat3x4, DMat3x4),
            Literal::DMat4x2(v) => cast_d2!(v, Mat4x2, DMat4x2),
            Literal::DMat4x3(v) => cast_d2!(v, Mat4x3, DMat4x3),

            _ => unreachable!(),
        }
    }
}

// temporarily out of service (genuinely not sure what this was intended for :wilted_rose:)
fn extract_const(value: Expr, token: TokCtx) -> parser::Result<LitExpr> {
    if let Expr::Literal(lit) = value {
        Ok(lit)
    } else {
        let example = generate_dummy_expression();
        Err(ParseErr {
            ty: ParseErrType::ConstantNotAConstant,
            ctx: token,
            hint: Some(format!(
                "try replacing the initialization expression with a literal like `{example}`"
            )),
        })
    }
}
