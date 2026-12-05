use crate::parser::ast::Ident;
use crate::parser::ast::expr::Expr;
use crate::parser::ast::stmt::StructStmt;
use crate::scope::{SymbolId, SymbolName};
use crate::token::TokCtx;
use itertools::Itertools;
use mvutils_proc_macro::TryFromString;
use std::fmt;
use std::fmt::{Display, Formatter};
use crate::parser::err::ParseErrType;
use crate::scope::ast::Literal;

#[derive(Clone, Debug)]
pub enum Type {
    Primitive(PrimitiveType, TokCtx),
    SingleType(SingleType),
    PathType(PathType),
    ArrayOf(ArrayType),
    TupleOf(TupleType),
    StructDef(StructType),
}

impl Display for Type {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let data = match self {
            Type::Primitive(ty, _) => ty.to_string(),
            Type::SingleType(ty) => ty.name.clone(),
            Type::PathType(ty) => ty.to_string(),
            Type::ArrayOf(ty) => ty.to_string(),
            Type::TupleOf(ty) => ty.to_string(),
            Type::StructDef(st) => st.to_string(),
        };

        f.write_str(&data)
    }
}

#[derive(Clone, Debug)]
pub struct SingleType {
    pub name: String,
    pub tkn: TokCtx,
}

impl SymbolName for SingleType {
    fn get_name(&self) -> &String {
        &self.name
    }

    fn get_error_token(&self) -> TokCtx {
        self.tkn.clone()
    }
}

#[derive(Clone, Debug)]
pub struct PathType {
    pub path_parts: Vec<Ident>,
    pub dot_tkns: Vec<TokCtx>,
    pub name: Ident,
}

#[derive(Clone, Debug)]
pub struct StructType {
    pub inner: Box<StructStmt>,
}

impl Display for StructType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut data = String::new();
        data.push('{');
        data.push_str(&*self.inner.name.val);
        data.push('}');
        f.write_str(&data)
    }
}

impl Display for PathType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut data = String::new();
        for part in &self.path_parts {
            data.push_str(part);
            data.push('.');
        }
        data.push_str(&self.name);
        f.write_str(&data)
    }
}

#[derive(Clone, Debug)]
pub struct ArrayType {
    pub component: Box<Type>,
    pub brack1_tkn: TokCtx,
    pub dimension: Option<Box<Expr>>,
    pub brack2_tkn: TokCtx,
    pub default_size: Option<u32>,
    pub default_size_tkn: Option<TokCtx>,
    pub default_kw_tkn: Option<TokCtx>,
}

impl Display for ArrayType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut data = self.component.to_string();
        data.push('[');
        if let Some(dim) = &self.dimension {
            data.push_str(&format!("{dim:?}"));
        } else if let Some(dim) = &self.default_size {
            data.push_str(&format!("default {}", *dim));
        }
        data.push(']');
        f.write_str(&data)
    }
}

#[derive(Clone, Debug)]
pub struct TupleType {
    pub paren1_tok: TokCtx,
    pub types: Vec<(Type, Option<TokCtx>)>,
    pub paren2_tok: TokCtx,
}

impl Display for TupleType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let inner = self.types.iter()
            .map(|t| format!("{t:?}"))
            .join(", ");
        let data = format!("({inner})");
        f.write_str(&data)
    }
}


#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PrimitivePrimitiveType {
    F32,
    F64,
    Int,
    UInt,
    Bool,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, TryFromString)]
pub enum PrimitiveType {
    #[casing(Lower)]
    F32,
    #[casing(Lower)]
    F64,
    #[casing(Lower)]
    Int,
    #[casing(Lower)]
    UInt,
    #[casing(Lower)]
    Bool,
    #[casing(Lower)]
    Vec2,
    #[casing(Lower)]
    Vec3,
    #[casing(Lower)]
    Vec4,
    #[casing(Lower)]
    IVec2,
    #[casing(Lower)]
    IVec3,
    #[casing(Lower)]
    IVec4,
    #[casing(Lower)]
    DVec2,
    #[casing(Lower)]
    DVec3,
    #[casing(Lower)]
    DVec4,
    #[casing(Lower)]
    BVec2,
    #[casing(Lower)]
    BVec3,
    #[casing(Lower)]
    BVec4,
    #[casing(Lower)]
    UVec2,
    #[casing(Lower)]
    UVec3,
    #[casing(Lower)]
    UVec4,
    #[casing(Lower)]
    Mat2,
    #[casing(Lower)]
    Mat3,
    #[casing(Lower)]
    Mat4,
    #[casing(Lower)]
    Mat2x3,
    #[casing(Lower)]
    Mat2x4,
    #[casing(Lower)]
    Mat3x2,
    #[casing(Lower)]
    Mat3x4,
    #[casing(Lower)]
    Mat4x2,
    #[casing(Lower)]
    Mat4x3,
    #[casing(Lower)]
    DMat2,
    #[casing(Lower)]
    DMat3,
    #[casing(Lower)]
    DMat4,
    #[casing(Lower)]
    DMat2x3,
    #[casing(Lower)]
    DMat2x4,
    #[casing(Lower)]
    DMat3x2,
    #[casing(Lower)]
    DMat3x4,
    #[casing(Lower)]
    DMat4x2,
    #[casing(Lower)]
    DMat4x3,
}

impl Display for PrimitiveType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let data = match self {
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Int => "int",
            Self::UInt => "uint",
            Self::Bool => "bool",
            Self::Vec2 => "vec2",
            Self::Vec3 => "vec3",
            Self::Vec4 => "vec4",
            Self::IVec2 => "ivec2",
            Self::IVec3 => "ivec3",
            Self::IVec4 => "ivec4",
            Self::DVec2 => "dvec2",
            Self::DVec3 => "dvec3",
            Self::DVec4 => "dvec4",
            Self::BVec2 => "bvec2",
            Self::BVec3 => "bvec3",
            Self::BVec4 => "bvec4",
            Self::UVec2 => "uvec2",
            Self::UVec3 => "uvec3",
            Self::UVec4 => "uvec4",
            Self::Mat2 => "mat2",
            Self::Mat3 => "mat3",
            Self::Mat4 => "mat4",
            Self::Mat2x3 => "mat2x3",
            Self::Mat2x4 => "mat2x4",
            Self::Mat3x2 => "mat3x2",
            Self::Mat3x4 => "mat3x4",
            Self::Mat4x2 => "mat4x2",
            Self::Mat4x3 => "mat4x3",
            Self::DMat2 => "dmat2",
            Self::DMat3 => "dmat3",
            Self::DMat4 => "dmat4",
            Self::DMat2x3 => "dmat2x3",
            Self::DMat2x4 => "dmat2x4",
            Self::DMat3x2 => "dmat3x2",
            Self::DMat3x4 => "dmat3x4",
            Self::DMat4x2 => "dmat4x2",
            Self::DMat4x3 => "dmat4x3",
        };
        f.write_str(data)
    }
}

impl From<PrimitivePrimitiveType> for PrimitiveType {
    fn from(value: PrimitivePrimitiveType) -> Self {
        match (value) {
            PrimitivePrimitiveType::F32 => PrimitiveType::F32,
            PrimitivePrimitiveType::F64 => PrimitiveType::F64,
            PrimitivePrimitiveType::Int => PrimitiveType::Int,
            PrimitivePrimitiveType::UInt => PrimitiveType::UInt,
            PrimitivePrimitiveType::Bool => PrimitiveType::Bool,
        }
    }
}