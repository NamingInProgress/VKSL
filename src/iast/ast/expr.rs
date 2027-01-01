use itertools::Either;
use crate::iast::ast::ILiteral;
use crate::iast::ast::ty::IType;
use crate::parser::ast::PrimitiveType;
use crate::scope::ast::expr::VarFlavour;
use crate::scope::builtins::BuiltinFn;
use crate::scope::SymbolId;
use crate::token::Operator;

#[derive(Clone, Debug)]
pub enum IExpr {
    Unary(UnaryExpr),
    Binary(BinExpr),
    FnCall(FnCallExpr),
    BuiltinFnCall(BuiltinFnCallExpr),
    Access(AccessExpr),
    Variable(VarExpr),
    Literal(ILiteral),
    Index(IndexExpr),
    PreFix(PreFixExpr),
    PostFix(PostFixExpr),
    Array(ArrayExpr),
    Assign(AssignExpr),
    As(AsExpr),
    Construct(ConstructExpr),
    Constructor(ConstructorExpr),
}

#[derive(Clone, Debug)]
pub struct UnaryExpr {
    pub op: Operator,
    pub expr: VarExpr,
    pub ty: IType,
}

#[derive(Clone, Debug)]
pub struct BinExpr {
    pub op: Operator,
    pub lhs: VarExpr,
    pub rhs: VarExpr,
    pub ty: IType,
}

#[derive(Clone, Debug)]
pub struct FnCallExpr {
    pub ident: SymbolId,
    pub args: Vec<VarExpr>,
    pub ty: IType,
}

#[derive(Clone, Debug)]
pub struct BuiltinFnCallExpr {
    pub function: BuiltinFn,
    pub args: Vec<VarExpr>,
    pub ty: IType,
}

#[derive(Clone, Debug)]
pub struct AccessExpr {
    pub parent: Box<IExpr>,
    pub child: SymbolId,
    pub ty: IType,
    pub parent_ty: Either<PrimitiveType, SymbolId>,
}

#[derive(Clone, Debug)]
pub struct VarExpr {
    pub ident: SymbolId,
    pub ty: IType,
}

#[derive(Clone, Debug)]
pub struct IndexExpr {
    pub array: Box<IExpr>,
    pub index: VarExpr,
    pub ty: IType,
    pub nonuniform: bool,
}

#[derive(Clone, Debug)]
pub struct PreFixExpr {
    pub op: Operator,
    pub expr: Box<IExpr>,
    pub ty: IType,
}

#[derive(Clone, Debug)]
pub struct PostFixExpr {
    pub op: Operator,
    pub expr: Box<IExpr>,
    pub ty: IType,
}

#[derive(Clone, Debug)]
pub struct ArrayExpr {
    pub args: Vec<VarExpr>,
    pub ty: IType,
}

#[derive(Clone, Debug)]
pub struct AssignExpr {
    pub lhs: Box<IExpr>,
    pub rhs: VarExpr,
    pub ty: IType,
}

#[derive(Clone, Debug)]
pub struct AsExpr {
    pub expr: VarExpr,
    pub target_ty: IType,
}

#[derive(Clone, Debug)]
pub struct ConstructExpr {
    pub ident: SymbolId,
    pub fields: Vec<FieldInit>,
}

#[derive(Clone, Debug)]
pub struct FieldInit {
    pub ident: SymbolId,
    pub expr: VarExpr,
}

#[derive(Clone, Debug)]
pub struct ConstructorExpr {
    pub ident: SymbolId,
    pub args: Vec<VarExpr>,
}

