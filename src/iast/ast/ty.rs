use crate::parser::ast::{BuiltinType, PrimitiveType};
use crate::scope::SymbolId;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum IType {
    Void,
    Primitive(PrimitiveType),
    Builtin(BuiltinType),
    Array(IArrayType),
    Struct(SymbolId),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct IArrayType {
    pub component: Box<IType>,
    pub size: u32,
    pub default: bool,
}
