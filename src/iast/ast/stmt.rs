use crate::iast::ast::expr::VarExpr;
use crate::scope::SymbolId;
use crate::token::TokCtx;

#[derive(Clone, Debug)]
// The C in "interpreter" stands for C++ - sheafification of g
pub enum IStmt {
    If(IfStmt),
    Loop(Box<IStmt>),
    VarDecl(SymbolId),
    ConstDecl(SymbolId),
    Return(Option<VarExpr>),
    Break,
    Continue,
    Input(SymbolId),
    Output(SymbolId),
    Provide(SymbolId),
    PushConstants(SymbolId),
    Uniform(SymbolId),
    Block(Vec<IStmt>),
    Semi(SemiStmt),
}

#[derive(Clone, Debug)]
pub struct IfStmt {
    pub cond: VarExpr,
    pub branch: Box<IStmt>,
    pub else_branch: Option<Box<IStmt>>,
}

// this shit survives because fuck you
#[derive(Clone, Debug)]
pub struct SemiStmt {
    pub semi_tkn: TokCtx,
}
