use std::collections::HashMap;
use itertools::Itertools;
use mvutils::utils::TetrahedronOp;
use crate::{compiler::VkslCompiler, iast::{ast::{expr::{AsExpr, BinExpr, BuiltinFnCallExpr, ConstructorExpr, FnCallExpr, IExpr, UnaryExpr, VarExpr}, ty::{IArrayType, IType}}, scope::{Sym, SymFn, SymStruct, SymVar, Symtab}}, parser::{self, mods::ResMods}, rc_danger_gasp_alarm, scope::{SharedScope, SymbolId, ast::{Ast, expr::{Expr, VarFlavour}, stmt::Stmt, ty::Type}}, symbol};
use crate::iast::ast::stmt::{IStmt, SemiStmt};
use crate::iast::scope::{Accesses, SymField, SymFnParam};
use crate::parser::err::{ParseErr, ParseErrType};
use crate::scope::ast::stmt::MethodDeclStmt;
use crate::scope::ast::tokens::ITokenHolder;
use crate::scope::FnParamFlavour;
use crate::token::TokCtx;

// I create ast!
pub struct IAstCreator<'compiler> {
    pub compiler: &'compiler mut VkslCompiler,
    
    pub itypes: HashMap<Vec<IType>, SymbolId>,
    pub scope: &'compiler SharedScope,
    pub symtab: Symtab,
    
    pub declares: Vec<SymbolId>,
    pub these: Vec<SymbolId>,
    pub stack: Vec<Vec<IStmt>>,
}

impl<'compiler> IAstCreator<'compiler> {
    pub fn new(compiler: &'compiler mut VkslCompiler, scope: &'compiler SharedScope) -> Self {
        Self {
            compiler,
            
            itypes: HashMap::new(),
            scope,
            symtab: Symtab::new(),
            
            declares: vec![],
            these: vec![],
            stack: vec![]
        }
    }
    
    pub fn handle(&mut self, old_ast: Ast) -> parser::Result<()> {
        for stmt in old_ast {
            self.handle_stmt(stmt)?;
        }
        
        Ok(())
    }
    
    pub fn handle_top_stmt(&mut self, ostmt: Stmt) -> parser::Result<()> {
        match ostmt {
            Stmt::MethodDecl(_) => todo!(),
            Stmt::VarDecl(_) => todo!(),
            Stmt::ConstDecl(_) => todo!(),
            Stmt::Input(_) => todo!(),
            Stmt::Output(_) => todo!(),
            Stmt::Provide(_) => todo!(),
            Stmt::PushConstants(_) => todo!(),
            Stmt::Uniform(_) => todo!(),
            Stmt::Struct(_) => todo!(),
            Stmt::Compound(_) => todo!(),
            
            Stmt::Semi(_) => Ok(()),
            s => Err(ParseErr {
                ty: ParseErrType::NotAllowed,
                ctx: s.merge_and_full(),
                hint: Some("this is not a top level compatible statement".to_string()),
            })
        }
    }
    
    pub fn handle_stmt(&mut self, ostmt: Stmt) -> parser::Result<()> {
        match ostmt {
            Stmt::If(if_stmt) => todo!(),
            Stmt::For(for_stmt) => todo!(),
            Stmt::While(while_stmt) => todo!(),
            Stmt::MethodDecl(method_decl_stmt) => todo!(),
            Stmt::VarDecl(var_decl_stmt) => todo!(),
            Stmt::ConstDecl(const_decl_stmt) => todo!(),
            Stmt::Return(return_stmt) => todo!(),
            Stmt::Yield(yield_stmt) => todo!(),
            Stmt::Break(break_stmt) => todo!(),
            Stmt::Continue(continue_stmt) => todo!(),
            Stmt::Struct(struct_stmt) => todo!(),
            Stmt::Block(block_stmt) => todo!(),
            Stmt::Compound(compound_stmt) => todo!(),
            Stmt::Expr(expr_stmt) => todo!(),
            
            Stmt::Semi(s) => {
                self.stack.last_mut().unwrap().push(IStmt::Semi(SemiStmt {
                    semi_tkn: s.semi_tkn,
                }));
                Ok(())
            },
            s => Err(ParseErr {
                ty: ParseErrType::NotAllowed,
                ctx: s.merge_and_full(),
                hint: Some("this statement is only allowed at top level".to_string()),
            })
        }
    }
    
    pub fn handle_expr(&mut self, oexpr: Expr) -> parser::Result<VarExpr> {
        match oexpr {
            Expr::Unary(u) => {
                let ty = self.handle_ty(u.ty.expect("Uh oh"))?;
                let expr = self.handle_expr(*u.expr)?;
                let vds = self.insert_var_sym(ty.clone(), Some(IExpr::Unary(UnaryExpr {
                    op: u.op,
                    expr,
                    ty,
                })))?;
                
                Ok(vds)
            },
            Expr::Binary(b) => {
                let ty = self.handle_ty(b.ty.expect("Uh oh"))?;
                let lhs = self.handle_expr(*b.lhs)?;
                let rhs = self.handle_expr(*b.rhs)?;
                let vds = self.insert_var_sym(ty.clone(), Some(IExpr::Binary(BinExpr {
                    op: b.op,
                    lhs,
                    rhs,
                    ty,
                })))?;

                Ok(vds)
            },
            Expr::FnCall(f) => {
                let ty = self.handle_ty(f.ty.expect("Uh oh"))?;
                let args = f.args.into_iter().map(|(x, _)| self.handle_expr(x)).try_collect::<_, Vec<_>, _>()?;
                let vds = self.insert_var_sym(ty.clone(), Some(IExpr::FnCall(FnCallExpr {
                    ident: f.ident.symbol,
                    args,
                    ty
                })))?;
                Ok(vds)
            },
            Expr::BuiltinFnCall(b) => {
                let ty = self.handle_ty(b.ty.expect("Uh oh"))?;
                let args = b.args.into_iter().map(|(x, _)| self.handle_expr(x)).try_collect::<_, Vec<_>, _>()?;
                
                let vds = self.insert_var_sym(ty.clone(), Some(IExpr::BuiltinFnCall(BuiltinFnCallExpr {
                    function: b.function,
                    args,
                    ty,
                })))?;
                
                Ok(vds)
            },
            Expr::Access(access_expr) => todo!(),
            Expr::Variable(v) => {
                todo!()
            },
            Expr::Literal(l) => {
                todo!()
            },
            Expr::Index(index_expr) => todo!(),
            Expr::Ternary(ternary_expr) => todo!(),
            Expr::PreFix(pre_fix_expr) => todo!(),
            Expr::PostFix(p) => {
                // let ty = self.handle_ty(p.ty.expect("Uh oh"))?;
                // let var_decl_sym = self.insert_var_sym(ty, Some(IExpr::PostFix(PostFixExpr {
                //     op: p.op,
                //     
                //     ty,
                // })))?;
                
                // Ok(var_decl_sym)
                todo!()
            },
            Expr::Tuple(t) => { // (1 2 3.0 vec4(1)) -> ty: (int int f32 vec4) __tuple_iifv4 { %1, %2, %3, %4 }
                let Type::Tuple(tuple_ty) = t.ty.unwrap() else { unreachable!() };
                let tuple_struct_sym = self.tuple_to_sym(tuple_ty.types)?;
                let transformed_args = t.args.into_iter().map(|(x, _)| self.handle_expr(x)).try_collect::<_, Vec<_>, _>()?;
                let flavour = self.decide_flavour(&transformed_args);
                
                let var_decl_sym = self.insert_var_sym(IType::Struct(tuple_struct_sym), Some(IExpr::Constructor(ConstructorExpr {
                    ident: tuple_struct_sym,
                    args: transformed_args,
                })))?;
                
                Ok(var_decl_sym)
            },
            Expr::Array(array_expr) => todo!(),
            Expr::Block(block_expr) => todo!(),
            Expr::Assign(assign_expr) => todo!(),
            Expr::Nonuniform(nonuniform_expr) => todo!(),
            Expr::TupleAccess(tuple_access_expr) => todo!(),
            Expr::AccessFnCall(access_fn_call_expr) => todo!(),
            Expr::This(_) => todo!(),//Ok(*self.these.last().unwrap()),
            Expr::As(a) => {
                let target_ty = self.handle_ty(a.target_ty)?;
                let new_expr = self.handle_expr(*a.expr)?;
                let vds = self.insert_var_sym(target_ty.clone(), Some(IExpr::As(AsExpr {
                    expr: new_expr,
                    target_ty,
                })))?;
                
                Ok(vds)
            },
            Expr::Construct(construct_expr) => todo!(),
            Expr::Constructor(constructor_expr) => todo!(),
            Expr::If(if_expr) => todo!(),
        }
    }
    
    pub fn decide_flavour(&self, exprs: &[VarExpr]) -> VarFlavour {
        todo!()
    }
    
    pub fn insert_var_sym(&mut self, ty: IType, init: Option<IExpr>) -> parser::Result<VarExpr> {
        let a = self.stack.last_mut().expect("should have thingies");

        let var_decl_sym = self.symtab.sym();
        self.symtab.insert_sym(var_decl_sym, rc_danger_gasp_alarm!(Sym::Variable(SymVar {
                    id: var_decl_sym,
                    ty: ty.clone(),
                    mods: ResMods::empty(),
                    cnst: false,
                    init,
                })));

        a.push(IStmt::VarDecl(var_decl_sym));
        Ok(VarExpr {
            ident: var_decl_sym,
            ty,
        })
    }
    
    pub fn tuple_to_sym(&mut self, types: Vec<(Type, Option<TokCtx>)>) -> parser::Result<SymbolId> {
        let new_types = types.into_iter().map(|(x, _)| self.handle_ty(x)).try_collect::<_, Vec<_>, _>()?;
        
        let entry = self.itypes.entry(new_types.clone());
        match entry {
            std::collections::hash_map::Entry::Occupied(e) => Ok(*e.get()),
            std::collections::hash_map::Entry::Vacant(e) => {
                let sym = self.symtab.sym();
                let mut syms = vec![];
                
                for ty in new_types {
                    let sym = self.symtab.sym();
                    self.symtab.insert_sym(sym, rc_danger_gasp_alarm!(Sym::Field(SymField {
                        id: sym,
                        ty,
                    })));
                    syms.push(sym);
                }
                
                self.symtab.insert_sym(sym, rc_danger_gasp_alarm!(Sym::Struct(SymStruct {
                    id: sym,
                    fields: syms,
                })));
                e.insert(sym);
                Ok(sym)
            },
        }
    }
    
    pub fn handle_ty(&mut self, otype: Type) -> parser::Result<IType> {
        match otype {
            Type::Void => Ok(IType::Void),
            Type::Builtin(b) => Ok(IType::Builtin(b.ty)),
            Type::Primitive(p) => Ok(IType::Primitive(p.ty)),
            Type::Tuple(t) => Ok(IType::Struct(self.tuple_to_sym(t.types)?)),
            
            Type::ArrayOf(a) => {
                todo!();
                // Ok(IType::Array(IArrayType {
                //     component: self.handle_ty(a.component.into()),
                //     size: a.
                // }))
            },
            Type::StructRef(s) => Ok(IType::Struct(s.sym)),
            Type::StructDef(s) => {
                let id = s.sym;
                self.handle_struct_def(id, s.methods)?;
                Ok(IType::Struct(id))
            },
            _ => todo!(),
        }
    }
    
    pub fn handle_struct_def(&mut self, sym: SymbolId, methods: Vec<MethodDeclStmt>) -> parser::Result<()> {
        self.declares.push(sym);
        let scope = self.scope;

        for meth in methods {
            self.handle_struct_method(meth, sym)?;
        }
        
        symbol!((scope => sym) as Struct, s => {
            for field in &s.fields {
                symbol!((scope => *field) as Field, sym => {
                    let ty = self.handle_ty(sym.ty.clone())?;
                    self.symtab.insert_sym(*field, rc_danger_gasp_alarm!(Sym::Field(SymField {
                        id: *field,
                        ty,
                    })))
                });
            }
            
            self.symtab.insert_sym(sym, rc_danger_gasp_alarm!(Sym::Struct(SymStruct { 
                id: sym, 
                fields: s.fields.clone() 
            })));
        });
        
        Ok(())
    }
    
    pub fn handle_struct_method(&mut self, method: MethodDeclStmt, parent: SymbolId) -> parser::Result<()> {
        self.declares.push(method.symbol);
        let scope = self.scope;
        let this_sym = self.symtab.sym();
        symbol!((scope => method.symbol) as Function, f => {
            self.symtab.insert_sym(this_sym, rc_danger_gasp_alarm!(Sym::FnParam(SymFnParam {
                id: this_sym,
                ty: IType::Struct(parent),
                flavour: f.writes_this.yn(FnParamFlavour::InOut, FnParamFlavour::In),
            })));
            
            for sym in &f.params {
                symbol!((scope => *sym) as FnParam, param => {
                    let ty = self.handle_ty(param.ty.clone())?;
                    self.symtab.insert_sym(*sym, rc_danger_gasp_alarm!(Sym::FnParam(SymFnParam {
                        id: *sym,
                        ty,
                        flavour: param.flavour
                    })));
                });
            }
            
            let mut params = f.params.clone();
            params.insert(0, this_sym);
            
            self.these.push(parent);
            self.stack.push(vec![]);
            self.handle_stmt(*method.block)?;
            let block = self.stack.pop().unwrap();
            self.these.pop();
            
            let return_type = self.handle_ty(f.return_type.clone())?;
            self.symtab.insert_sym(f.id, rc_danger_gasp_alarm!(Sym::Function(SymFn {
                id: f.id,
                params: f.params.clone(),
                return_type,
                block,
                accesses: f.accesses.clone(),
            })));
        });
        
        Ok(())
    }
}