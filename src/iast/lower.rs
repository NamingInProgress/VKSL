use std::collections::HashMap;
use itertools::Itertools;
use crate::{compiler::VkslCompiler, iast::{ast::ty::{IArrayType, IType}, scope::{Sym, SymFn, SymStruct, Symtab}}, parser, rc_danger_gasp_alarm, scope::{SharedScope, SymbolId, ast::{Ast, expr::Expr, stmt::Stmt, ty::Type}}, symbol};
use crate::token::TokCtx;

// I create ast!
pub struct IAstCreator<'compiler> {
    pub compiler: &'compiler mut VkslCompiler,
    
    pub itypes: HashMap<Vec<IType>, SymbolId>,
    pub scope: &'compiler SharedScope,
    pub symtab: Symtab,
}

impl<'compiler> IAstCreator<'compiler> {
    pub fn new(compiler: &'compiler mut VkslCompiler, scope: &'compiler SharedScope) -> Self {
        Self {
            compiler,
            
            itypes: HashMap::new(),
            scope,
            symtab: Symtab::new(),
        }
    }
    
    pub fn handle(&mut self, old_ast: Ast) -> parser::Result<()> {
        for stmt in old_ast {
            self.handle_stmt(stmt)?;
        }
        
        Ok(())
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
            Stmt::Input(input_stmt) => todo!(),
            Stmt::Output(output_stmt) => todo!(),
            Stmt::Provide(provide_stmt) => todo!(),
            Stmt::PushConstants(push_constants_stmt) => todo!(),
            Stmt::Uniform(uniform_stmt) => todo!(),
            Stmt::Struct(struct_stmt) => todo!(),
            Stmt::Block(block_stmt) => todo!(),
            Stmt::Compound(compound_stmt) => todo!(),
            Stmt::Expr(expr_stmt) => todo!(),
            Stmt::Semi(semi_stmt) => todo!(),
        }
    }
    
    pub fn handle_expr(&mut self, oexpr: Expr) -> parser::Result<SymbolId> {
        match oexpr {
            Expr::Unary(unary_expr) => todo!(),
            Expr::Binary(bin_expr) => todo!(),
            Expr::FnCall(fn_call_expr) => todo!(),
            Expr::BuiltinFnCall(builtin_fn_call_expr) => todo!(),
            Expr::Access(access_expr) => todo!(),
            Expr::Variable(var_expr) => todo!(),
            Expr::Literal(lit_expr) => todo!(),
            Expr::Index(index_expr) => todo!(),
            Expr::Ternary(ternary_expr) => todo!(),
            Expr::PreFix(pre_fix_expr) => todo!(),
            Expr::PostFix(post_fix_expr) => todo!(),
            Expr::Tuple(t) => { // (1 2 3.0 vec4(1)) -> ty: (int int f32 vec4) __tuple_iifv4 { %1, %2, %3, %4 }
                let Type::Tuple(tuple_ty) = t.ty.unwrap() else { unreachable!() };
                let sym = self.tuple_to_sym(tuple_ty.types)?;
                
                
                todo!()
            },
            Expr::Array(array_expr) => todo!(),
            Expr::Block(block_expr) => todo!(),
            Expr::Assign(assign_expr) => todo!(),
            Expr::Nonuniform(nonuniform_expr) => todo!(),
            Expr::TupleAccess(tuple_access_expr) => todo!(),
            Expr::AccessFnCall(access_fn_call_expr) => todo!(),
            Expr::This(this_expr) => todo!(),
            Expr::As(as_expr) => todo!(),
            Expr::Construct(construct_expr) => todo!(),
            Expr::Constructor(constructor_expr) => todo!(),
            Expr::If(if_expr) => todo!(),
        }
    }
    
    pub fn tuple_to_sym(&mut self, types: Vec<(Type, Option<TokCtx>)>) -> parser::Result<SymbolId> {
        let num_types = types.len();
        let new_types = types.into_iter().map(|(x, _)| self.handle_ty(x)).try_collect::<_, Vec<_>, _>()?;
        
        let entry = self.itypes.entry(new_types);
        match entry {
            std::collections::hash_map::Entry::Occupied(e) => Ok(e.get().clone()),
            std::collections::hash_map::Entry::Vacant(e) => {
                let sym = self.symtab.sym();
                let mut syms = vec![];
                
                for i in 0..num_types {
                    syms[i] = self.symtab.sym();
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
                self.handle_struct_def(id)?;
                Ok(IType::Struct(id))
            },
            _ => todo!(),
        }
    }
    
    pub fn handle_struct_def(&mut self, sym: SymbolId) -> parser::Result<()> {
        let scope = self.scope;
        symbol!((scope => sym) as Struct, s => {
            for meth in &s.methods {
                self.handle_struct_method(*meth)?;
            }
            
            self.symtab.insert_sym(sym, rc_danger_gasp_alarm!(Sym::Struct(SymStruct { 
                id: sym, 
                fields: s.fields.clone() 
            })));
        });
        
        Ok(())
    }
    
    pub fn handle_struct_method(&mut self, sym: SymbolId) -> parser::Result<()> {
        let scope = self.scope;
        symbol!((scope => sym) as Function, f => {
            let return_type = self.handle_ty(f.return_type.clone())?;
            self.symtab.insert_sym(f.id, rc_danger_gasp_alarm!(Sym::Function(SymFn {
                id: f.id,
                params: f.params.clone(),
                return_type
            })));
        });
        Ok(())
    }
}