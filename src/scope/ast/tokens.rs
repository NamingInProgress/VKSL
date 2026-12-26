use crate::scope::ast::expr::{AccessExpr, AccessFnCallExpr, ArrayExpr, AsExpr, AssignExpr, BinExpr, BlockExpr, BuiltinFnCallExpr, ConstructExpr, ConstructorExpr, Expr, FnCallExpr, IfExpr, IndexExpr, LitExpr, NonuniformExpr, PostFixExpr, PreFixExpr, TernaryExpr, ThisExpr, TupleAccessExpr, TupleExpr, UnaryExpr, VarExpr};
use crate::scope::ast::stmt::{BlockStmt, BreakStmt, CompoundStmt, ConstDeclStmt, ContinueStmt, ExprStmt, ExtensionStmt, ForStmt, IfStmt, InputStmt, MethodDeclStmt, OutputStmt, ProvideStmt, PushConstantsStmt, ReturnStmt, SemiStmt, Stmt, StructStmt, UniformStmt, VarDeclStmt, WhileStmt, YieldStmt};
use crate::scope::ast::ty::{ArrayType, BuiltinRef, PrimitiveRef, StructDef, StructRef, TupleDef, Type};
use crate::token::TokCtx;

pub trait ITokenHolder {
    fn head(&self) -> TokCtx;
    fn tail(&self) -> TokCtx;
    fn merge_and_full(&self) -> TokCtx {
        TokCtx::merge(self.head(), self.tail())
    }
}

impl ITokenHolder for Stmt {
    fn head(&self) -> TokCtx {
        match self {
            Stmt::If(s) => s.head(),
            Stmt::For(s) => s.head(),
            Stmt::While(s) => s.head(),
            Stmt::MethodDecl(s) => s.head(),
            Stmt::VarDecl(s) => s.head(),
            Stmt::ConstDecl(s) => s.head(),
            Stmt::Return(s) => s.head(),
            Stmt::Yield(s) => s.head(),
            Stmt::Break(s) => s.head(),
            Stmt::Continue(s) => s.head(),
            Stmt::Extension(s) => s.head(),
            Stmt::Input(s) => s.head(),
            Stmt::Output(s) => s.head(),
            Stmt::Provide(s) => s.head(),
            Stmt::PushConstants(s) => s.head(),
            Stmt::Uniform(s) => s.head(),
            Stmt::Struct(s) => s.head(),
            Stmt::Block(s) => s.head(),
            Stmt::Compound(s) => s.head(),
            Stmt::Expr(s) => s.head(),
            Stmt::Semi(s) => s.head(),
        }
    }

    fn tail(&self) -> TokCtx {
        match self {
            Stmt::If(s) => s.tail(),
            Stmt::For(s) => s.tail(),
            Stmt::While(s) => s.tail(),
            Stmt::MethodDecl(s) => s.tail(),
            Stmt::VarDecl(s) => s.tail(),
            Stmt::ConstDecl(s) => s.tail(),
            Stmt::Return(s) => s.tail(),
            Stmt::Yield(s) => s.tail(),
            Stmt::Break(s) => s.tail(),
            Stmt::Continue(s) => s.tail(),
            Stmt::Extension(s) => s.tail(),
            Stmt::Input(s) => s.tail(),
            Stmt::Output(s) => s.tail(),
            Stmt::Provide(s) => s.tail(),
            Stmt::PushConstants(s) => s.tail(),
            Stmt::Uniform(s) => s.tail(),
            Stmt::Struct(s) => s.tail(),
            Stmt::Block(s) => s.tail(),
            Stmt::Compound(s) => s.tail(),
            Stmt::Expr(s) => s.tail(),
            Stmt::Semi(s) => s.tail(),
        }
    }
}

impl ITokenHolder for IfStmt {
    fn head(&self) -> TokCtx {
        self.if_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        if let Some(ref no) = self.else_branch {
            no.tail()
        } else {
            self.branch.tail()
        }
    }
}

impl ITokenHolder for ForStmt {
    fn head(&self) -> TokCtx {
        self.for_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.block.tail()
    }
}

impl ITokenHolder for WhileStmt {
    fn head(&self) -> TokCtx {
        self.while_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.block.tail()
    }
}

impl ITokenHolder for MethodDeclStmt {
    fn head(&self) -> TokCtx {
        self.fn_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.block.tail()
    }
}

impl ITokenHolder for VarDeclStmt {
    fn head(&self) -> TokCtx {
        self.let_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for ConstDeclStmt {
    fn head(&self) -> TokCtx {
        self.let_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for ReturnStmt {
    fn head(&self) -> TokCtx {
        self.return_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for YieldStmt {
    fn head(&self) -> TokCtx {
        self.yield_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for BreakStmt {
    fn head(&self) -> TokCtx {
        self.break_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for ContinueStmt {
    fn head(&self) -> TokCtx {
        self.continue_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for ExtensionStmt {
    fn head(&self) -> TokCtx {
        self.extension_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for InputStmt {
    fn head(&self) -> TokCtx {
        self.input_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for OutputStmt {
    fn head(&self) -> TokCtx {
        self.output_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for ProvideStmt {
    fn head(&self) -> TokCtx {
        self.provide_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for PushConstantsStmt {
    fn head(&self) -> TokCtx {
        self.push_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for UniformStmt {
    fn head(&self) -> TokCtx {
        self.uniform_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for StructStmt {
    fn head(&self) -> TokCtx {
        self.struct_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.close_tkn.clone()
    }
}

impl ITokenHolder for BlockStmt {
    fn head(&self) -> TokCtx {
        self.l_brace.clone()
    }

    fn tail(&self) -> TokCtx {
        self.r_brace.clone()
    }
}

impl ITokenHolder for CompoundStmt {
    fn head(&self) -> TokCtx {
        self.components.first().map(|a| a.head()).unwrap_or(TokCtx::empty())
    }

    fn tail(&self) -> TokCtx {
        self.components.last().map(|a| a.head()).unwrap_or(TokCtx::empty())
    }
}

impl ITokenHolder for ExprStmt {
    fn head(&self) -> TokCtx {
        self.expr.head()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for SemiStmt {
    fn head(&self) -> TokCtx {
        self.semi_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.semi_tkn.clone()
    }
}

impl ITokenHolder for Expr {
    fn head(&self) -> TokCtx {
        match self {
            Expr::Unary(e) => e.head(),
            Expr::Binary(e) => e.head(),
            Expr::FnCall(e) => e.head(),
            Expr::BuiltinFnCall(e) => e.head(),
            Expr::Access(e) => e.head(),
            Expr::Variable(e) => e.head(),
            Expr::Literal(e) => e.head(),
            Expr::Index(e) => e.head(),
            Expr::Ternary(e) => e.head(),
            Expr::PreFix(e) => e.head(),
            Expr::PostFix(e) => e.head(),
            Expr::Tuple(e) => e.head(),
            Expr::Array(e) => e.head(),
            Expr::Block(e) => e.head(),
            Expr::Assign(e) => e.head(),
            Expr::Nonuniform(e) => e.head(),
            Expr::TupleAccess(e) => e.head(),
            Expr::AccessFnCall(e) => e.head(),
            Expr::This(e) => e.head(),
            Expr::As(e) => e.head(),
            Expr::Construct(e) => e.head(),
            Expr::Constructor(e) => e.head(),
            Expr::If(e) => e.head(),
        }
    }

    fn tail(&self) -> TokCtx {
        match self {
            Expr::Unary(e) => e.tail(),
            Expr::Binary(e) => e.tail(),
            Expr::FnCall(e) => e.tail(),
            Expr::BuiltinFnCall(e) => e.tail(),
            Expr::Access(e) => e.tail(),
            Expr::Variable(e) => e.tail(),
            Expr::Literal(e) => e.tail(),
            Expr::Index(e) => e.tail(),
            Expr::Ternary(e) => e.tail(),
            Expr::PreFix(e) => e.tail(),
            Expr::PostFix(e) => e.tail(),
            Expr::Tuple(e) => e.tail(),
            Expr::Array(e) => e.tail(),
            Expr::Block(e) => e.tail(),
            Expr::Assign(e) => e.tail(),
            Expr::Nonuniform(e) => e.tail(),
            Expr::TupleAccess(e) => e.tail(),
            Expr::AccessFnCall(e) => e.tail(),
            Expr::This(e) => e.tail(),
            Expr::As(e) => e.tail(),
            Expr::Construct(e) => e.tail(),
            Expr::Constructor(e) => e.tail(),
            Expr::If(e) => e.tail(),
        }
    }
}

impl ITokenHolder for UnaryExpr {
    fn head(&self) -> TokCtx {
        self.op_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.expr.tail()
    }
}

impl ITokenHolder for BinExpr {
    fn head(&self) -> TokCtx {
        self.lhs.head()
    }

    fn tail(&self) -> TokCtx {
        self.rhs.tail()
    }
}

impl ITokenHolder for FnCallExpr {
    fn head(&self) -> TokCtx {
        self.ident.tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.close_tkn.clone()
    }
}

impl ITokenHolder for BuiltinFnCallExpr {
    fn head(&self) -> TokCtx {
        self.name_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.close_tkn.clone()
    }
}

impl ITokenHolder for AccessExpr {
    fn head(&self) -> TokCtx {
        self.parent.head()
    }

    fn tail(&self) -> TokCtx {
        self.child.tkn.clone()
    }
}

impl ITokenHolder for VarExpr {
    fn head(&self) -> TokCtx {
        self.ident.tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.ident.tkn.clone()
    }
}

impl ITokenHolder for LitExpr {
    fn head(&self) -> TokCtx {
        self.lit_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.lit_tkn.clone()
    }
}

impl ITokenHolder for IndexExpr {
    fn head(&self) -> TokCtx {
        self.array.head()
    }

    fn tail(&self) -> TokCtx {
        self.close_tkn.clone()
    }
}

impl ITokenHolder for TernaryExpr {
    fn head(&self) -> TokCtx {
        self.cond.head()
    }

    fn tail(&self) -> TokCtx {
        self.no.tail()
    }
}

impl ITokenHolder for PreFixExpr {
    fn head(&self) -> TokCtx {
        self.op_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.expr.tail()
    }
}

impl ITokenHolder for PostFixExpr {
    fn head(&self) -> TokCtx {
        self.expr.head()
    }

    fn tail(&self) -> TokCtx {
        self.op_tkn.clone()
    }
}

impl ITokenHolder for TupleExpr {
    fn head(&self) -> TokCtx {
        self.open_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.close_tkn.clone()
    }
}

impl ITokenHolder for ArrayExpr {
    fn head(&self) -> TokCtx {
        self.open_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.close_tkn.clone()
    }
}

impl ITokenHolder for BlockExpr {
    fn head(&self) -> TokCtx {
        self.open_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.close_tkn.clone()
    }
}

impl ITokenHolder for AssignExpr {
    fn head(&self) -> TokCtx {
        self.lhs.head()
    }

    fn tail(&self) -> TokCtx {
        self.rhs.tail()
    }
}

impl ITokenHolder for NonuniformExpr {
    fn head(&self) -> TokCtx {
        self.nonuniform_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.expr.tail()
    }
}

impl ITokenHolder for TupleAccessExpr {
    fn head(&self) -> TokCtx {
        self.tuple.head()
    }

    fn tail(&self) -> TokCtx {
        self.component_tkn.clone()
    }
}

impl ITokenHolder for AccessFnCallExpr {
    fn head(&self) -> TokCtx {
        self.parent.head()
    }

    fn tail(&self) -> TokCtx {
        self.close_tkn.clone()
    }
}

impl ITokenHolder for ThisExpr {
    fn head(&self) -> TokCtx {
        self.this_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.this_tkn.clone()
    }
}

impl ITokenHolder for AsExpr {
    fn head(&self) -> TokCtx {
        self.expr.head()
    }

    fn tail(&self) -> TokCtx {
        self.target_ty.tail()
    }
}

impl ITokenHolder for ConstructExpr {
    fn head(&self) -> TokCtx {
        self.name.tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.brace2_tkn.clone()
    }
}

impl ITokenHolder for ConstructorExpr {
    fn head(&self) -> TokCtx {
        self.ident.tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.close_tkn.clone()
    }
}

impl ITokenHolder for IfExpr {
    fn head(&self) -> TokCtx {
        self.if_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.else_branch.tail()
    }
}

impl ITokenHolder for Type {
    fn head(&self) -> TokCtx {
        match self {
            Type::Void => TokCtx::empty(),
            Type::Never => TokCtx::empty(),
            Type::Builtin(t) => t.head(),
            Type::Primitive(t) => t.head(),
            Type::ArrayOf(t) => t.head(),
            Type::StructRef(t) => t.head(),
            Type::StructDef(t) => t.head(),
            Type::Tuple(t) => t.head(),
        }
    }

    fn tail(&self) -> TokCtx {
        match self {
            Type::Void => TokCtx::empty(),
            Type::Never => TokCtx::empty(),
            Type::Builtin(t) => t.tail(),
            Type::Primitive(t) => t.tail(),
            Type::ArrayOf(t) => t.tail(),
            Type::StructRef(t) => t.tail(),
            Type::StructDef(t) => t.tail(),
            Type::Tuple(t) => t.tail(),
        }
    }
}

impl ITokenHolder for BuiltinRef {
    fn head(&self) -> TokCtx {
        self.tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.tkn.clone()
    }
}

impl ITokenHolder for PrimitiveRef {
    fn head(&self) -> TokCtx {
        self.tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.tkn.clone()
    }
}

impl ITokenHolder for ArrayType {
    fn head(&self) -> TokCtx {
        self.component.head()
    }

    fn tail(&self) -> TokCtx {
        self.brack2_tkn.clone()
    }
}

impl ITokenHolder for StructRef {
    fn head(&self) -> TokCtx {
        self.name_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.name_tkn.clone()
    }
}

impl ITokenHolder for StructDef {
    fn head(&self) -> TokCtx {
        self.struct_tkn.clone()
    }

    fn tail(&self) -> TokCtx {
        self.brace2_tkn.clone()
    }
}

impl ITokenHolder for TupleDef {
    fn head(&self) -> TokCtx {
        self.paren1_tok.clone()
    }

    fn tail(&self) -> TokCtx {
        self.paren2_tok.clone()
    }
}