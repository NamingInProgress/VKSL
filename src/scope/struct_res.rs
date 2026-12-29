use crate::parser;
use crate::parser::ast::{MethodDeclStmt, StructStmt, VarDeclStmt};
use crate::parser::err::{ParseErr, ParseErrType};
use crate::scope::{COUNTER_ID, ResolvedScope, SharedScope, SymbolSpecies};
use std::collections::hash_map::Entry;

type PAst = parser::ast::Ast;
type PStmt = parser::ast::Stmt;
type PExpr = parser::ast::Expr;
type PType = parser::ast::Type;

type Result<T> = parser::Result<T>;

// TODO: huge imporant todo GASP ALARM: this must be updated so that in the first phase we retain the tokens for each name, and errors should display source files

// TODO: VERY IMPORANT: currently structs with functions fuck themselves very very hard, this needs to be changed
fn handle_struct(stmt: &mut StructStmt, scope: &SharedScope) -> Result<()> {
    let struct_scope = ResolvedScope::with_parent(scope.clone());

    for method in &mut stmt.methods {
        handle_fn(method, &struct_scope)?;
    }

    for field in &mut stmt.fields {
        handle_type(&mut field.ty, &struct_scope)?;
    }

    stmt.fut_scope = Some(struct_scope);

    let name = stmt.name.val.clone();
    let mut guard = scope.borrow_mut();
    let symbol_id = mvutils::utils::next_id(COUNTER_ID);

    stmt.symbol_id = Some(symbol_id);

    let entry = guard.by_name.entry(name.clone());
    match entry {
        Entry::Occupied(_) => {
            let hint = format!("consider removing one of the symbols `{name}`");
            let e = ParseErr {
                ty: ParseErrType::DuplicateStruct(name),
                ctx: stmt.name.tkn.clone(),
                hint: Some(hint),
            };
            return Err(e);
        }
        Entry::Vacant(ve) => {
            ve.insert(symbol_id);
            guard
                .species
                .borrow_mut()
                .insert(symbol_id, SymbolSpecies::Type);
        }
    }

    Ok(())
}

fn handle_fn(stmt: &mut MethodDeclStmt, scope: &SharedScope) -> Result<()> {
    let fn_scope = ResolvedScope::with_parent(scope.clone());

    if let Some(ty) = &mut stmt.return_type {
        handle_type(ty, &fn_scope)?;
    }
    handle_stmt(&mut stmt.block, &fn_scope)?;

    stmt.fut_scope = Some(fn_scope);

    let name = stmt.name.val.clone();
    let mut guard = scope.borrow_mut();
    let symbol_id = mvutils::utils::next_id(COUNTER_ID);

    stmt.symbol_id = Some(symbol_id);

    let entry = guard.by_name.entry(name.clone());
    match entry {
        Entry::Occupied(_) => {
            let hint = format!("consider removing one of the symbols `{name}`");
            let e = ParseErr {
                ty: ParseErrType::DuplicateFn(name),
                ctx: stmt.name.tkn.clone(),
                hint: Some(hint),
            };
            return Err(e);
        }
        Entry::Vacant(ve) => {
            ve.insert(symbol_id);
            guard
                .species
                .borrow_mut()
                .insert(symbol_id, SymbolSpecies::Fn);
        }
    }

    Ok(())
}

fn handle_const(stmt: &mut VarDeclStmt, scope: &SharedScope) -> Result<()> {
    let name = stmt.name.val.clone();
    let mut guard = scope.borrow_mut();
    let symbol_id = mvutils::utils::next_id(COUNTER_ID);

    stmt.symbol_id = Some(symbol_id);

    let entry = guard.by_name.entry(name.clone());
    match entry {
        Entry::Occupied(_) => {
            let hint = format!("consider removing one of the symbols `{name}`");
            let e = ParseErr {
                ty: ParseErrType::DuplicateVar(name),
                ctx: stmt.name.tkn.clone(),
                hint: Some(hint),
            };
            return Err(e);
        }
        Entry::Vacant(ve) => {
            ve.insert(symbol_id);
            guard
                .species
                .borrow_mut()
                .insert(symbol_id, SymbolSpecies::Ident);
        }
    }

    Ok(())
}

fn handle_type(ty: &mut PType, scope: &SharedScope) -> Result<()> {
    match ty {
        PType::StructDef(sd) => {
            handle_struct(&mut *sd.inner, scope)?;
        }
        PType::ArrayOf(a) => {
            handle_type(&mut a.component, scope)?;
        }
        PType::TupleOf(t) => {
            for (t, _) in &mut t.types {
                handle_type(t, scope)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn handle_ast(ast: &mut PAst) -> Result<SharedScope> {
    let scope = ResolvedScope::global();
    for stmt in ast {
        handle_stmt(stmt, &scope)?;
    }
    Ok(scope)
}

fn handle_stmt(stmt: &mut PStmt, scope: &SharedScope) -> Result<()> {
    match stmt {
        PStmt::For(s) => {
            let for_scope = ResolvedScope::with_parent(scope.clone());
            if let Some(expr) = &mut s.start_cond {
                handle_expr(expr, &for_scope)?;
            }
            if let Some(expr) = &mut s.cond {
                handle_expr(expr, &for_scope)?;
            }
            if let Some(expr) = &mut s.after_run {
                handle_expr(expr, &for_scope)?;
            }
            handle_stmt(&mut s.block, &for_scope)?;
            s.fut_scope = Some(for_scope);
        }
        PStmt::If(s) => {
            handle_expr(&mut s.cond, scope)?;
            handle_stmt(&mut s.branch, scope)?;
            if let Some(else_branch) = &mut s.else_branch {
                handle_stmt(else_branch, scope)?;
            }
        }
        PStmt::While(s) => {
            handle_expr(&mut s.cond, scope)?;
            handle_stmt(&mut s.block, scope)?;
        }
        PStmt::MethodDecl(s) => {
            handle_fn(s, scope)?;
        }
        PStmt::VarDecl(s) => {
            if s.cnst {
                handle_const(s, scope)?;
            }
            if let Some(ty) = &mut s.ty {
                handle_type(ty, scope)?;
            }
            if let Some(expr) = s.init.as_mut() {
                handle_expr(expr, scope)?;
            }
        }
        PStmt::Input(s) => {
            handle_type(&mut s.ty, scope)?;
        }
        PStmt::Output(s) => {
            handle_type(&mut s.ty, scope)?;
        }
        PStmt::Provide(s) => {
            handle_type(&mut s.ty, scope)?;
        }
        PStmt::PushConstants(s) => {
            handle_type(&mut s.ty, scope)?;
        }
        PStmt::Uniform(s) => {
            handle_type(&mut s.ty, scope)?;
        }
        PStmt::Struct(s) => {
            handle_struct(s, scope)?;
        }
        PStmt::Block(s) => {
            let new_scope = ResolvedScope::with_parent(scope.clone());
            for s in &mut s.stmts {
                handle_stmt(s, &new_scope)?;
            }
            s.fut_scope = Some(new_scope);
        }
        PStmt::Compound(s) => {
            for s in &mut s.components {
                handle_stmt(s, scope)?;
            }
        }
        PStmt::Expr(e) => {
            handle_expr(&mut e.expr, scope)?;
        }
        PStmt::Return(r) => {
            if let Some(ref mut expr) = r.expr {
                handle_expr(expr, scope)?;
            }
        }
        PStmt::Yield(y) => {
            handle_expr(&mut y.expr, scope)?;
        }
        PStmt::Break(_)
        | PStmt::Continue(_)
        | PStmt::Extension(_)
        | PStmt::Semi(_)
        | PStmt::Include(_) => {
            // we can ignore this!!!
        }
    };
    Ok(())
}

fn handle_expr(expr: &mut PExpr, scope: &SharedScope) -> Result<()> {
    match expr {
        PExpr::Unary(e) => {
            handle_expr(&mut e.expr, scope)?;
        }
        PExpr::Binary(e) => {
            handle_expr(&mut e.lhs, scope)?;
            handle_expr(&mut e.rhs, scope)?;
        }
        PExpr::FnCall(e) => {
            for (e, _) in &mut e.args {
                handle_expr(e, scope)?;
            }
        }
        PExpr::Access(e) => {
            handle_expr(&mut e.parent, scope)?;
        }
        PExpr::Index(e) => {
            handle_expr(&mut e.array, scope)?;
            handle_expr(&mut e.index, scope)?;
        }
        PExpr::Ternary(e) => {
            handle_expr(&mut e.yes, scope)?;
            handle_expr(&mut e.no, scope)?;
            handle_expr(&mut e.cond, scope)?;
        }
        PExpr::PreFix(e) => {
            handle_expr(&mut e.expr, scope)?;
        }
        PExpr::PostFix(e) => {
            handle_expr(&mut e.expr, scope)?;
        }
        PExpr::Tuple(e) => {
            for (e, _) in &mut e.args {
                handle_expr(e, scope)?;
            }
        }
        PExpr::Array(e) => {
            for (e, _) in &mut e.args {
                handle_expr(e, scope)?;
            }
        }
        PExpr::Block(e) => {
            let new_scope = ResolvedScope::with_parent(scope.clone());
            for s in &mut e.block {
                handle_stmt(s, &new_scope)?;
            }
            e.fut_scope = Some(new_scope);
        }
        PExpr::Assign(e) => {
            handle_expr(&mut e.lhs, scope)?;
            handle_expr(&mut e.rhs, scope)?;
        }
        PExpr::Nonuniform(e) => {
            handle_expr(&mut e.expr, scope)?;
        }
        PExpr::TupleAccess(e) => {
            handle_expr(&mut e.tuple, scope)?;
        }
        PExpr::AccessFnCall(e) => {
            handle_expr(&mut e.parent, scope)?;
            for (e, _) in &mut e.args {
                handle_expr(e, scope)?;
            }
        }
        PExpr::Construct(e) => {
            for (e, _) in &mut e.fields {
                handle_expr(&mut e.expr, scope)?;
            }
        }
        PExpr::As(e) => {
            handle_type(&mut e.ty, scope)?;
        }
        PExpr::If(s) => {
            handle_expr(&mut s.cond, scope)?;
            handle_stmt(&mut s.branch, scope)?;
            handle_stmt(&mut s.else_branch, scope)?;
        }
        PExpr::This(_) | PExpr::Literal(_) | PExpr::Variable(_) => {
            //YOOO WE CAN SKIP NO WORK HERE
        }
    }

    Ok(())
}
