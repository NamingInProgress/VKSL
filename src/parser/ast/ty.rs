use crate::parser::ast::Ident;
use crate::parser::ast::expr::Expr;
use crate::parser::ast::stmt::StructStmt;
use crate::parser::err::ParseErrType;
use crate::scope::SymbolName;
use crate::token::TokCtx;
use itertools::Itertools;
use mvutils_proc_macro::TryFromString;
use std::fmt;
use std::fmt::{Display, Formatter};

#[derive(Clone, Debug)]
pub enum Type {
    Primitive(PrimitiveType, TokCtx),
    BuiltinType(BuiltinType, TokCtx),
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
            Type::BuiltinType(ty, _) => ty.to_string(),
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
        let inner = self.types.iter().map(|t| format!("{t:?}")).join(", ");
        let data = format!("({inner})");
        f.write_str(&data)
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum PrimitivePrimitiveType {
    F32,
    F64,
    Int,
    UInt,
    Bool,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, TryFromString, Hash)]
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

impl PrimitiveType {
    pub fn from_parts(
        prim: PrimitivePrimitiveType,
        outer_dim: Option<usize>,
        inner_dim: Option<usize>,
    ) -> Self {
        macro_rules! match_num {
            ($value:ident, $t1:ident, $t2:ident, $t3:ident, $t4:ident) => {
                match $value {
                    1 => PrimitiveType::$t1,
                    2 => PrimitiveType::$t2,
                    3 => PrimitiveType::$t3,
                    4 => PrimitiveType::$t4,
                    _ => unreachable!(),
                }
            };
        }

        macro_rules! match_mat {
            (
                $inner:ident, $outer:ident,
                $t11:ident, $t21:ident, $t31:ident, $t41:ident,
                $t12:ident, $t22:ident, $t32:ident, $t42:ident,
                $t13:ident, $t23:ident, $t33:ident, $t43:ident,
                $t14:ident, $t24:ident, $t34:ident, $t44:ident
            ) => {
                match $outer {
                    1 => match_num!($inner, $t11, $t21, $t31, $t41),
                    2 => match_num!($inner, $t12, $t22, $t32, $t42),
                    3 => match_num!($inner, $t13, $t23, $t33, $t43),
                    4 => match_num!($inner, $t14, $t24, $t34, $t44),
                    _ => unreachable!(),
                }
            };
        }

        if let Some(inner) = inner_dim
            && let Some(outer) = outer_dim
        {
            match prim {
                PrimitivePrimitiveType::F32 => match_mat!(
                    inner, outer, F32, Vec2, Vec3, Vec4, Vec2, Mat2, Mat3x2, Mat4x2, Vec3, Mat2x3,
                    Mat3, Mat4x3, Vec4, Mat2x4, Mat3x4, Mat4
                ),
                PrimitivePrimitiveType::F64 => match_mat!(
                    inner, outer, F64, DVec2, DVec3, DVec4, DVec2, DMat2, DMat3x2, DMat4x2, DVec3,
                    DMat2x3, DMat3, DMat4x3, DVec4, DMat2x4, DMat3x4, DMat4
                ),
                _ => unreachable!(),
            }
        } else if let Some(outer) = outer_dim {
            match prim {
                PrimitivePrimitiveType::F32 => match_num!(outer, F32, Vec2, Vec3, Vec4),
                PrimitivePrimitiveType::F64 => match_num!(outer, F64, DVec2, DVec3, DVec4),
                PrimitivePrimitiveType::Int => match_num!(outer, Int, IVec2, IVec3, IVec4),
                PrimitivePrimitiveType::UInt => match_num!(outer, UInt, UVec2, UVec3, UVec4),
                PrimitivePrimitiveType::Bool => match_num!(outer, Bool, BVec2, BVec3, BVec4),
            }
        } else {
            prim.into()
        }
    }

    pub fn is_castable(&self, to: PrimitiveType) -> bool {
        macro_rules! is_to {
            ($($ty:ident),*) => {
                matches!(to, $(PrimitiveType::$ty)|*)
            };
        }
        match self {
            PrimitiveType::F64 | PrimitiveType::F32 => is_to!(F32, F64, Int, UInt),
            PrimitiveType::Int | PrimitiveType::UInt => is_to!(F32, F64, Int, UInt, Bool),
            PrimitiveType::Bool => is_to!(Int, UInt, Bool),

            PrimitiveType::DVec2 | PrimitiveType::Vec2 => is_to!(Vec2, DVec2, IVec2, UVec2),
            PrimitiveType::DVec3 | PrimitiveType::Vec3 => is_to!(Vec3, DVec3, IVec3, UVec3),
            PrimitiveType::DVec4 | PrimitiveType::Vec4 => is_to!(Vec4, DVec4, IVec4, UVec4),

            PrimitiveType::IVec2 | PrimitiveType::UVec2 => is_to!(Vec2, DVec2, IVec2, UVec2, BVec2),
            PrimitiveType::IVec3 | PrimitiveType::UVec3 => is_to!(Vec3, DVec3, IVec3, UVec3, BVec3),
            PrimitiveType::IVec4 | PrimitiveType::UVec4 => is_to!(Vec4, DVec4, IVec4, UVec4, BVec4),

            PrimitiveType::BVec2 => is_to!(BVec2, IVec2, UVec2),
            PrimitiveType::BVec3 => is_to!(BVec3, IVec3, UVec3),
            PrimitiveType::BVec4 => is_to!(BVec4, IVec4, UVec4),

            PrimitiveType::DMat2 | PrimitiveType::Mat2 => is_to!(Mat2, DMat2),
            PrimitiveType::DMat3 | PrimitiveType::Mat3 => is_to!(Mat3, DMat3),
            PrimitiveType::DMat4 | PrimitiveType::Mat4 => is_to!(Mat4, DMat4),

            PrimitiveType::DMat2x3 | PrimitiveType::Mat2x3 => is_to!(Mat2x3, DMat2x3),
            PrimitiveType::DMat2x4 | PrimitiveType::Mat2x4 => is_to!(Mat2x4, DMat2x4),
            PrimitiveType::DMat3x2 | PrimitiveType::Mat3x2 => is_to!(Mat3x2, DMat3x2),
            PrimitiveType::DMat3x4 | PrimitiveType::Mat3x4 => is_to!(Mat3x4, DMat3x4),
            PrimitiveType::DMat4x2 | PrimitiveType::Mat4x2 => is_to!(Mat4x2, DMat4x2),
            PrimitiveType::DMat4x3 | PrimitiveType::Mat4x3 => is_to!(Mat4x3, DMat4x3),
        }
    }
    
    pub fn maybe_cast(&self, to: PrimitiveType) -> PrimitiveType {
        if self.is_castable(to) {
            to
        } else {
            self.clone()
        }
    }

    pub fn in_between_cast_type(&self, to: PrimitiveType) -> Option<PrimitiveType> {
        macro_rules! if_return {
            ($($target:ident),*; $ret:ident) => {
                if matches!(to, $(PrimitiveType::$target)|*) { Some(PrimitiveType::$ret) } else { None }
            };
        }
        match self {
            PrimitiveType::F32 | PrimitiveType::F64 => if_return!(Bool; Int),

            PrimitiveType::Bool => if_return!(F32, F64; Bool),

            PrimitiveType::Vec2 | PrimitiveType::DVec2 => if_return!(BVec2; IVec2),
            PrimitiveType::Vec3 | PrimitiveType::DVec3 => if_return!(BVec3; IVec3),
            PrimitiveType::Vec4 | PrimitiveType::DVec4 => if_return!(BVec4; IVec4),

            PrimitiveType::BVec2 => if_return!(Vec2, DVec2; IVec2),
            PrimitiveType::BVec3 => if_return!(Vec3, DVec3; IVec3),
            PrimitiveType::BVec4 => if_return!(Vec4, DVec4; IVec4),

            _ => None,
        }
    }

    pub fn is_swizzleable(&self) -> bool {
        matches!(
            self,
            PrimitiveType::Vec2
                | PrimitiveType::Vec3
                | PrimitiveType::Vec4
                | PrimitiveType::IVec2
                | PrimitiveType::IVec3
                | PrimitiveType::IVec4
                | PrimitiveType::BVec2
                | PrimitiveType::BVec3
                | PrimitiveType::BVec4
                | PrimitiveType::DVec2
                | PrimitiveType::DVec3
                | PrimitiveType::DVec4
                | PrimitiveType::UVec2
                | PrimitiveType::UVec3
                | PrimitiveType::UVec4
                | PrimitiveType::Mat2
                | PrimitiveType::Mat3
                | PrimitiveType::Mat4
                | PrimitiveType::Mat2x3
                | PrimitiveType::Mat2x4
                | PrimitiveType::Mat3x2
                | PrimitiveType::Mat3x4
                | PrimitiveType::Mat4x2
                | PrimitiveType::Mat4x3
                | PrimitiveType::DMat2
                | PrimitiveType::DMat3
                | PrimitiveType::DMat4
                | PrimitiveType::DMat2x3
                | PrimitiveType::DMat2x4
                | PrimitiveType::DMat3x2
                | PrimitiveType::DMat3x4
                | PrimitiveType::DMat4x2
                | PrimitiveType::DMat4x3
        )
    }

    // i would love to call it like "columns" but hoenstly i can never tell whether shit
    // is column or row major, and also vecs can techincally count as both depending
    // on vec * mat (n rows) || mat * vec (n cols)
    pub fn outer_dim(&self) -> usize {
        match self {
            PrimitiveType::Vec2
            | PrimitiveType::IVec2
            | PrimitiveType::BVec2
            | PrimitiveType::DVec2
            | PrimitiveType::UVec2
            | PrimitiveType::Mat2
            | PrimitiveType::Mat3x2
            | PrimitiveType::Mat4x2
            | PrimitiveType::DMat2
            | PrimitiveType::DMat3x2
            | PrimitiveType::DMat4x2 => 2,

            PrimitiveType::Vec3
            | PrimitiveType::IVec3
            | PrimitiveType::BVec3
            | PrimitiveType::DVec3
            | PrimitiveType::UVec3
            | PrimitiveType::Mat3
            | PrimitiveType::Mat2x3
            | PrimitiveType::Mat4x3
            | PrimitiveType::DMat3
            | PrimitiveType::DMat2x3
            | PrimitiveType::DMat4x3 => 3,

            PrimitiveType::Vec4
            | PrimitiveType::IVec4
            | PrimitiveType::BVec4
            | PrimitiveType::DVec4
            | PrimitiveType::UVec4
            | PrimitiveType::Mat4
            | PrimitiveType::Mat2x4
            | PrimitiveType::Mat3x4
            | PrimitiveType::DMat4
            | PrimitiveType::DMat2x4
            | PrimitiveType::DMat3x4 => 4,

            PrimitiveType::F32 |
            PrimitiveType::F64 |
            PrimitiveType::Int |
            PrimitiveType::UInt |
            PrimitiveType::Bool => 1,
        }
    }

    pub fn inner_dim(&self) -> usize {
        match self {
            s if s.is_vector() => 1,

            PrimitiveType::Mat2
            | PrimitiveType::Mat2x3
            | PrimitiveType::Mat2x4
            | PrimitiveType::DMat2
            | PrimitiveType::DMat2x3
            | PrimitiveType::DMat2x4 => 2,

            PrimitiveType::Mat3
            | PrimitiveType::Mat3x2
            | PrimitiveType::Mat3x4
            | PrimitiveType::DMat3
            | PrimitiveType::DMat3x2
            | PrimitiveType::DMat3x4 => 3,

            PrimitiveType::Mat4
            | PrimitiveType::Mat4x2
            | PrimitiveType::Mat4x3
            | PrimitiveType::DMat4
            | PrimitiveType::DMat4x2
            | PrimitiveType::DMat4x3 => 4,

            _ => unreachable!(),
        }
    }

    pub fn single_vec_size(&self) -> Option<usize> {
        match self {
            PrimitiveType::F32
            | PrimitiveType::Int
            | PrimitiveType::Bool
            | PrimitiveType::F64
            | PrimitiveType::UInt => Some(1),

            PrimitiveType::Vec2
            | PrimitiveType::IVec2
            | PrimitiveType::BVec2
            | PrimitiveType::DVec2
            | PrimitiveType::UVec2 => Some(2),

            PrimitiveType::Vec3
            | PrimitiveType::IVec3
            | PrimitiveType::BVec3
            | PrimitiveType::DVec3
            | PrimitiveType::UVec3 => Some(3),

            PrimitiveType::Vec4
            | PrimitiveType::IVec4
            | PrimitiveType::BVec4
            | PrimitiveType::DVec4
            | PrimitiveType::UVec4 => Some(4),

            _ => None,
        }
    }

    pub fn component_ty(&self) -> PrimitiveType {
        match self {
            PrimitiveType::Bool
            | PrimitiveType::BVec2
            | PrimitiveType::BVec3
            | PrimitiveType::BVec4 => PrimitiveType::Bool,
            PrimitiveType::Int
            | PrimitiveType::IVec2
            | PrimitiveType::IVec3
            | PrimitiveType::IVec4 => PrimitiveType::Int,
            PrimitiveType::UInt
            | PrimitiveType::UVec2
            | PrimitiveType::UVec3
            | PrimitiveType::UVec4 => PrimitiveType::UInt,
            PrimitiveType::F32
            | PrimitiveType::Vec2
            | PrimitiveType::Vec3
            | PrimitiveType::Vec4 => PrimitiveType::F32,
            PrimitiveType::F64
            | PrimitiveType::DVec2
            | PrimitiveType::DVec3
            | PrimitiveType::DVec4 => PrimitiveType::F64,

            PrimitiveType::Mat2 | PrimitiveType::Mat2x3 | PrimitiveType::Mat2x4 => {
                PrimitiveType::Vec2
            }
            PrimitiveType::Mat3 | PrimitiveType::Mat3x2 | PrimitiveType::Mat3x4 => {
                PrimitiveType::Vec3
            }
            PrimitiveType::Mat4 | PrimitiveType::Mat4x2 | PrimitiveType::Mat4x3 => {
                PrimitiveType::Vec4
            }

            PrimitiveType::DMat2 | PrimitiveType::DMat2x3 | PrimitiveType::DMat2x4 => {
                PrimitiveType::DVec2
            }
            PrimitiveType::DMat3 | PrimitiveType::DMat3x2 | PrimitiveType::DMat3x4 => {
                PrimitiveType::DVec3
            }
            PrimitiveType::DMat4 | PrimitiveType::DMat4x2 | PrimitiveType::DMat4x3 => {
                PrimitiveType::DVec4
            }
        }
    }

    pub fn matrix_component_ty(&self) -> PrimitiveType {
        match self {
            PrimitiveType::Mat2 | PrimitiveType::Mat2x3 | PrimitiveType::Mat2x4 => {
                PrimitiveType::Vec2
            }
            PrimitiveType::Mat3 | PrimitiveType::Mat3x2 | PrimitiveType::Mat3x4 => {
                PrimitiveType::Vec3
            }
            PrimitiveType::Mat4 | PrimitiveType::Mat4x2 | PrimitiveType::Mat4x3 => {
                PrimitiveType::Vec4
            }

            PrimitiveType::DMat2 | PrimitiveType::DMat2x3 | PrimitiveType::DMat2x4 => {
                PrimitiveType::DVec2
            }
            PrimitiveType::DMat3 | PrimitiveType::DMat3x2 | PrimitiveType::DMat3x4 => {
                PrimitiveType::DVec3
            }
            PrimitiveType::DMat4 | PrimitiveType::DMat4x2 | PrimitiveType::DMat4x3 => {
                PrimitiveType::DVec4
            }
            t => *t,
        }
    }

    pub fn primitive_ty(&self) -> PrimitivePrimitiveType {
        match self {
            PrimitiveType::Bool
            | PrimitiveType::BVec2
            | PrimitiveType::BVec3
            | PrimitiveType::BVec4 => PrimitivePrimitiveType::Bool,
            PrimitiveType::Int
            | PrimitiveType::IVec2
            | PrimitiveType::IVec3
            | PrimitiveType::IVec4 => PrimitivePrimitiveType::Int,
            PrimitiveType::UInt
            | PrimitiveType::UVec2
            | PrimitiveType::UVec3
            | PrimitiveType::UVec4 => PrimitivePrimitiveType::UInt,
            PrimitiveType::F32
            | PrimitiveType::Vec2
            | PrimitiveType::Vec3
            | PrimitiveType::Vec4
            | PrimitiveType::Mat2
            | PrimitiveType::Mat3
            | PrimitiveType::Mat4
            | PrimitiveType::Mat2x3
            | PrimitiveType::Mat2x4
            | PrimitiveType::Mat3x2
            | PrimitiveType::Mat3x4
            | PrimitiveType::Mat4x2
            | PrimitiveType::Mat4x3 => PrimitivePrimitiveType::F32,
            PrimitiveType::F64
            | PrimitiveType::DVec2
            | PrimitiveType::DVec3
            | PrimitiveType::DVec4
            | PrimitiveType::DMat2
            | PrimitiveType::DMat3
            | PrimitiveType::DMat4
            | PrimitiveType::DMat2x3
            | PrimitiveType::DMat2x4
            | PrimitiveType::DMat3x2
            | PrimitiveType::DMat3x4
            | PrimitiveType::DMat4x2
            | PrimitiveType::DMat4x3 => PrimitivePrimitiveType::F64,
        }
    }

    // do not remind me that matches!() exists, I had a brain fart when writing the following 3 methods
    pub fn is_primitive(&self) -> bool {
        match self {
            PrimitiveType::F32
            | PrimitiveType::F64
            | PrimitiveType::Int
            | PrimitiveType::UInt
            | PrimitiveType::Bool => true,
            _ => false,
        }
    }

    pub fn is_vector(&self) -> bool {
        match self {
            PrimitiveType::Vec2
            | PrimitiveType::Vec3
            | PrimitiveType::Vec4
            | PrimitiveType::DVec2
            | PrimitiveType::DVec3
            | PrimitiveType::DVec4
            | PrimitiveType::IVec2
            | PrimitiveType::IVec3
            | PrimitiveType::IVec4
            | PrimitiveType::UVec2
            | PrimitiveType::UVec3
            | PrimitiveType::UVec4
            | PrimitiveType::BVec2
            | PrimitiveType::BVec3
            | PrimitiveType::BVec4 => true,
            _ => false,
        }
    }

    pub fn is_matrix(&self) -> bool {
        match self {
            PrimitiveType::Mat2
            | PrimitiveType::DMat2
            | PrimitiveType::Mat3
            | PrimitiveType::DMat3
            | PrimitiveType::Mat4
            | PrimitiveType::DMat4
            | PrimitiveType::Mat2x3
            | PrimitiveType::DMat2x3
            | PrimitiveType::Mat2x4
            | PrimitiveType::DMat2x4
            | PrimitiveType::Mat3x2
            | PrimitiveType::DMat3x2
            | PrimitiveType::Mat3x4
            | PrimitiveType::DMat3x4
            | PrimitiveType::Mat4x2
            | PrimitiveType::DMat4x2
            | PrimitiveType::Mat4x3
            | PrimitiveType::DMat4x3 => true,
            _ => false,
        }
    }

    pub fn swizzle(&self, parts: Vec<usize>) -> Result<PrimitiveType, usize> {
        macro_rules! swizzle {
            ($n:expr, $v1:ident, $v2:ident, $v3:ident, $v4:ident) => {{
                for (i, &part) in parts.iter().enumerate() {
                    if part as usize >= $n {
                        return Err(i);
                    }
                }

                Ok(match parts.len() {
                    1 => PrimitiveType::$v1,
                    2 => PrimitiveType::$v2,
                    3 => PrimitiveType::$v3,
                    4 => PrimitiveType::$v4,
                    _ => unreachable!(),
                })
            }};
        }

        match self {
            PrimitiveType::Vec2 => swizzle!(2, F32, Vec2, Vec3, Vec4),
            PrimitiveType::Vec3 => swizzle!(3, F32, Vec2, Vec3, Vec4),
            PrimitiveType::Vec4 => swizzle!(4, F32, Vec2, Vec3, Vec4),

            PrimitiveType::IVec2 => swizzle!(2, Int, IVec2, IVec3, IVec4),
            PrimitiveType::IVec3 => swizzle!(3, Int, IVec2, IVec3, IVec4),
            PrimitiveType::IVec4 => swizzle!(4, Int, IVec2, IVec3, IVec4),

            PrimitiveType::BVec2 => swizzle!(2, Bool, BVec2, BVec3, BVec4),
            PrimitiveType::BVec3 => swizzle!(3, Bool, BVec2, BVec3, BVec4),
            PrimitiveType::BVec4 => swizzle!(4, Bool, BVec2, BVec3, BVec4),

            PrimitiveType::DVec2 => swizzle!(2, F64, DVec2, DVec3, DVec4),
            PrimitiveType::DVec3 => swizzle!(3, F64, DVec2, DVec3, DVec4),
            PrimitiveType::DVec4 => swizzle!(4, F64, DVec2, DVec3, DVec4),

            PrimitiveType::UVec2 => swizzle!(2, UInt, UVec2, UVec3, UVec4),
            PrimitiveType::UVec3 => swizzle!(3, UInt, UVec2, UVec3, UVec4),
            PrimitiveType::UVec4 => swizzle!(4, UInt, UVec2, UVec3, UVec4),

            PrimitiveType::Mat2 => swizzle!(2, Vec2, Mat2, Mat2x3, Mat2x4),
            PrimitiveType::Mat3 => swizzle!(3, Vec3, Mat3x2, Mat3, Mat3x4),
            PrimitiveType::Mat4 => swizzle!(4, Vec4, Mat4x2, Mat4x3, Mat4),
            PrimitiveType::Mat2x3 => swizzle!(3, Vec2, Mat2, Mat2x3, Mat2x4),
            PrimitiveType::Mat2x4 => swizzle!(4, Vec2, Mat2, Mat2x3, Mat2x4),
            PrimitiveType::Mat3x2 => swizzle!(2, Vec3, Mat3x2, Mat3, Mat3x4),
            PrimitiveType::Mat3x4 => swizzle!(4, Vec3, Mat3x2, Mat3, Mat3x4),
            PrimitiveType::Mat4x2 => swizzle!(2, Vec4, Mat4x2, Mat4x3, Mat4),
            PrimitiveType::Mat4x3 => swizzle!(3, Vec4, Mat4x2, Mat4x3, Mat4),

            PrimitiveType::DMat2 => swizzle!(2, DVec2, DMat2, DMat2x3, DMat2x4),
            PrimitiveType::DMat3 => swizzle!(3, DVec3, DMat3x2, DMat3, DMat3x4),
            PrimitiveType::DMat4 => swizzle!(4, DVec4, DMat4x2, DMat4x3, DMat4),
            PrimitiveType::DMat2x3 => swizzle!(3, DVec2, DMat2, DMat2x3, DMat2x4),
            PrimitiveType::DMat2x4 => swizzle!(4, DVec2, DMat2, DMat2x3, DMat2x4),
            PrimitiveType::DMat3x2 => swizzle!(2, DVec3, DMat3x2, DMat3, DMat3x4),
            PrimitiveType::DMat3x4 => swizzle!(4, DVec3, DMat3x2, DMat3, DMat3x4),
            PrimitiveType::DMat4x2 => swizzle!(2, DVec4, DMat4x2, DMat4x3, DMat4),
            PrimitiveType::DMat4x3 => swizzle!(3, DVec4, DMat4x2, DMat4x3, DMat4),

            _ => unreachable!(),
        }
    }

    pub fn try_cast(
        l: PrimitiveType,
        r: PrimitiveType,
    ) -> Result<(PrimitiveType, PrimitiveType), ParseErrType> {
        let (l_ppt, r_ppt) = (l.primitive_ty(), r.primitive_ty());

        if l_ppt == r_ppt {
            return Ok((l, r));
        }

        match (r, l_ppt) {
            (PrimitiveType::Int, PrimitivePrimitiveType::F32) => {
                return Ok((l, PrimitiveType::F32));
            }
            (PrimitiveType::UInt, PrimitivePrimitiveType::F32) => {
                return Ok((l, PrimitiveType::F32));
            }
            (PrimitiveType::F32, PrimitivePrimitiveType::F64) => {
                return Ok((l, PrimitiveType::F64));
            }

            // Statistically less probable
            (PrimitiveType::Int, PrimitivePrimitiveType::F64) => {
                return Ok((l, PrimitiveType::F64));
            }
            (PrimitiveType::UInt, PrimitivePrimitiveType::F64) => {
                return Ok((l, PrimitiveType::F64));
            }
            _ => {}
        }

        // Statistically even less probable
        match (l, r_ppt) {
            (PrimitiveType::Int, PrimitivePrimitiveType::F32) => {
                return Ok((PrimitiveType::F32, r));
            }
            (PrimitiveType::UInt, PrimitivePrimitiveType::F32) => {
                return Ok((PrimitiveType::F32, r));
            }
            (PrimitiveType::F32, PrimitivePrimitiveType::F64) => {
                return Ok((PrimitiveType::F64, r));
            }

            // Statistically less probable
            (PrimitiveType::Int, PrimitivePrimitiveType::F64) => {
                return Ok((PrimitiveType::F64, r));
            }
            (PrimitiveType::UInt, PrimitivePrimitiveType::F64) => {
                return Ok((PrimitiveType::F64, r));
            }
            _ => {}
        }

        Err(ParseErrType::InvalidImplicitCast(l.into(), r.into()))
    }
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
        match value {
            PrimitivePrimitiveType::F32 => PrimitiveType::F32,
            PrimitivePrimitiveType::F64 => PrimitiveType::F64,
            PrimitivePrimitiveType::Int => PrimitiveType::Int,
            PrimitivePrimitiveType::UInt => PrimitiveType::UInt,
            PrimitivePrimitiveType::Bool => PrimitiveType::Bool,
        }
    }
}

// non numbers or whatever that can like have shit done to it
#[derive(Copy, Clone, Debug, Eq, PartialEq, TryFromString, Hash)]
#[allow(non_snake_case)]
pub enum BuiltinType {
    #[custom("image1D")]
    Image1D,
    #[custom("image2D")]
    Image2D,
    #[custom("image3D")]
    Image3D,
    #[custom("imageCube")]
    ImageCube,
    #[custom("sampler1D")]
    Sampler1D,
    #[custom("sampler2D")]
    Sampler2D,
    #[custom("sampler3D")]
    Sampler3D,
    #[custom("samplerCube")]
    SamplerCube,
    #[custom("isampler1D")]
    ISampler1D,
    #[custom("isampler2D")]
    ISampler2D,
    #[custom("isampler3D")]
    ISampler3D,
    #[custom("isamplerCube")]
    ISamplerCube,
    #[custom("image1DArray")]
    Image1DArray,
    #[custom("image2DArray")]
    Image2DArray,
    #[custom("imageCubeArray")]
    ImageCubeArray,
    #[custom("image2DMS")]
    Image2DMS,
    #[custom("image2DMSArray")]
    Image2DMSArray,
    #[custom("imageBuffer")]
    ImageBuffer,
    #[custom("iimage1D")]
    IImage1D,
    #[custom("iimage2D")]
    IImage2D,
    #[custom("iimage3D")]
    IImage3D,
    #[custom("iimageCube")]
    IImageCube,
    #[custom("iimage1DArray")]
    IImage1DArray,
    #[custom("iimage2DArray")]
    IImage2DArray,
    #[custom("iimageCubeArray")]
    IImageCubeArray,
    #[custom("iimage2DMS")]
    IImage2DMS,
    #[custom("iimage2DMSArray")]
    IImage2DMSArray,
    #[custom("iimageBuffer")]
    IImageBuffer,
    #[custom("uimage1D")]
    UImage1D,
    #[custom("uimage2D")]
    UImage2D,
    #[custom("uimage3D")]
    UImage3D,
    #[custom("uimageCube")]
    UImageCube,
    #[custom("uimage1DArray")]
    UImage1DArray,
    #[custom("uimage2DArray")]
    UImage2DArray,
    #[custom("uimageCubeArray")]
    UImageCubeArray,
    #[custom("uimage2DMS")]
    UImage2DMS,
    #[custom("uimage2DMSArray")]
    UImage2DMSArray,
    #[custom("uimageBuffer")]
    UImageBuffer,
    #[custom("sampler1DArray")]
    Sampler1DArray,
    #[custom("sampler2DArray")]
    Sampler2DArray,
    #[custom("samplerCubeArray")]
    SamplerCubeArray,
    #[custom("sampler2DMS")]
    Sampler2DMS,
    #[custom("sampler2DMSArray")]
    Sampler2DMSArray,
    #[custom("samplerBuffer")]
    SamplerBuffer,
    #[custom("isampler1DArray")]
    ISampler1DArray,
    #[custom("isampler2DArray")]
    ISampler2DArray,
    #[custom("isamplerCubeArray")]
    ISamplerCubeArray,
    #[custom("isampler2DMS")]
    ISampler2DMS,
    #[custom("isampler2DMSArray")]
    ISampler2DMSArray,
    #[custom("isamplerBuffer")]
    ISamplerBuffer,
    #[custom("usampler1D")]
    USampler1D,
    #[custom("usampler2D")]
    USampler2D,
    #[custom("usampler3D")]
    USampler3D,
    #[custom("usamplerCube")]
    USamplerCube,
    #[custom("usampler1DArray")]
    USampler1DArray,
    #[custom("usampler2DArray")]
    USampler2DArray,
    #[custom("usamplerCubeArray")]
    USamplerCubeArray,
    #[custom("usampler2DMS")]
    USampler2DMS,
    #[custom("usampler2DMSArray")]
    USampler2DMSArray,
    #[custom("usamplerBuffer")]
    USamplerBuffer,
    #[custom("sampler1DShadow")]
    Sampler1DShadow,
    #[custom("sampler2DShadow")]
    Sampler2DShadow,
    #[custom("samplerCubeShadow")]
    SamplerCubeShadow,
    #[custom("sampler1DArrayShadow")]
    Sampler1DArrayShadow,
    #[custom("sampler2DArrayShadow")]
    Sampler2DArrayShadow,
    #[custom("samplerCubeArrayShadow")]
    SamplerCubeArrayShadow,
    #[custom("texture1D")]
    Texture1D,
    #[custom("texture2D")]
    Texture2D,
    #[custom("texture3D")]
    Texture3D,
    #[custom("textureCube")]
    TextureCube,
    #[custom("texture1DArray")]
    Texture1DArray,
    #[custom("texture2DArray")]
    Texture2DArray,
    #[custom("textureCubeArray")]
    TextureCubeArray,
    #[custom("texture2DMS")]
    Texture2DMS,
    #[custom("texture2DMSArray")]
    Texture2DMSArray,
    #[custom("textureBuffer")]
    TextureBuffer,
    #[custom("itexture1D")]
    ITexture1D,
    #[custom("itexture2D")]
    ITexture2D,
    #[custom("itexture3D")]
    ITexture3D,
    #[custom("itextureCube")]
    ITextureCube,
    #[custom("itexture1DArray")]
    ITexture1DArray,
    #[custom("itexture2DArray")]
    ITexture2DArray,
    #[custom("itextureCubeArray")]
    ITextureCubeArray,
    #[custom("itexture2DMS")]
    ITexture2DMS,
    #[custom("itexture2DMSArray")]
    ITexture2DMSArray,
    #[custom("itextureBuffer")]
    ITextureBuffer,
    #[custom("utexture1D")]
    UTexture1D,
    #[custom("utexture2D")]
    UTexture2D,
    #[custom("utexture3D")]
    UTexture3D,
    #[custom("utextureCube")]
    UTextureCube,
    #[custom("utexture1DArray")]
    UTexture1DArray,
    #[custom("utexture2DArray")]
    UTexture2DArray,
    #[custom("utextureCubeArray")]
    UTextureCubeArray,
    #[custom("utexture2DMS")]
    UTexture2DMS,
    #[custom("utexture2DMSArray")]
    UTexture2DMSArray,
    #[custom("utextureBuffer")]
    UTextureBuffer,
    #[custom("sampler")]
    Sampler,
    #[custom("samplerShadow")]
    SamplerShadow,
    #[custom("subpassInput")]
    SubpassInput,
    #[custom("subpassInputMS")]
    SubpassInputMS,
    #[custom("isubpassInput")]
    ISubpassInput,
    #[custom("isubpassInputMS")]
    ISubpassInputMS,
    #[custom("usubpassInput")]
    USubpassInput,
    #[custom("usubpassInputMS")]
    USubpassInputMS,
    #[custom("accelerationStructure")]
    AccelerationStructure,
    #[custom("rayQuery")]
    RayQuery,
}

impl Display for BuiltinType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let data = match self {
            BuiltinType::Image1D => "image1D",
            BuiltinType::Image2D => "image2D",
            BuiltinType::Image3D => "image3D",
            BuiltinType::ImageCube => "imageCube",
            BuiltinType::Sampler1D => "sampler1D",
            BuiltinType::Sampler2D => "sampler2D",
            BuiltinType::Sampler3D => "sampler3D",
            BuiltinType::SamplerCube => "samplerCube",
            BuiltinType::ISampler1D => "isampler1D",
            BuiltinType::ISampler2D => "isampler2D",
            BuiltinType::ISampler3D => "isampler3D",
            BuiltinType::ISamplerCube => "isamplerCube",
            BuiltinType::Image1DArray => "image1DArray",
            BuiltinType::Image2DArray => "image2DArray",
            BuiltinType::ImageCubeArray => "imageCubeArray",
            BuiltinType::Image2DMS => "image2DMS",
            BuiltinType::Image2DMSArray => "image2DMSArray",
            BuiltinType::ImageBuffer => "imageBuffer",
            BuiltinType::IImage1D => "iimage1D",
            BuiltinType::IImage2D => "iimage2D",
            BuiltinType::IImage3D => "iimage3D",
            BuiltinType::IImageCube => "iimageCube",
            BuiltinType::IImage1DArray => "iimage1DArray",
            BuiltinType::IImage2DArray => "iimage2DArray",
            BuiltinType::IImageCubeArray => "iimageCubeArray",
            BuiltinType::IImage2DMS => "iimage2DMS",
            BuiltinType::IImage2DMSArray => "iimage2DMSArray",
            BuiltinType::IImageBuffer => "iimageBuffer",
            BuiltinType::UImage1D => "uimage1D",
            BuiltinType::UImage2D => "uimage2D",
            BuiltinType::UImage3D => "uimage3D",
            BuiltinType::UImageCube => "uimageCube",
            BuiltinType::UImage1DArray => "uimage1DArray",
            BuiltinType::UImage2DArray => "uimage2DArray",
            BuiltinType::UImageCubeArray => "uimageCubeArray",
            BuiltinType::UImage2DMS => "uimage2DMS",
            BuiltinType::UImage2DMSArray => "uimage2DMSArray",
            BuiltinType::UImageBuffer => "uimageBuffer",
            BuiltinType::Sampler1DArray => "sampler1DArray",
            BuiltinType::Sampler2DArray => "sampler2DArray",
            BuiltinType::SamplerCubeArray => "samplerCubeArray",
            BuiltinType::Sampler2DMS => "sampler2DMS",
            BuiltinType::Sampler2DMSArray => "sampler2DMSArray",
            BuiltinType::SamplerBuffer => "samplerBuffer",
            BuiltinType::ISampler1DArray => "isampler1DArray",
            BuiltinType::ISampler2DArray => "isampler2DArray",
            BuiltinType::ISamplerCubeArray => "isamplerCubeArray",
            BuiltinType::ISampler2DMS => "isampler2DMS",
            BuiltinType::ISampler2DMSArray => "isampler2DMSArray",
            BuiltinType::ISamplerBuffer => "isamplerBuffer",
            BuiltinType::USampler1D => "usampler1D",
            BuiltinType::USampler2D => "usampler2D",
            BuiltinType::USampler3D => "usampler3D",
            BuiltinType::USamplerCube => "usamplerCube",
            BuiltinType::USampler1DArray => "usampler1DArray",
            BuiltinType::USampler2DArray => "usampler2DArray",
            BuiltinType::USamplerCubeArray => "usamplerCubeArray",
            BuiltinType::USampler2DMS => "usampler2DMS",
            BuiltinType::USampler2DMSArray => "usampler2DMSArray",
            BuiltinType::USamplerBuffer => "usamplerBuffer",
            BuiltinType::Sampler1DShadow => "sampler1DShadow",
            BuiltinType::Sampler2DShadow => "sampler2DShadow",
            BuiltinType::SamplerCubeShadow => "samplerCubeShadow",
            BuiltinType::Sampler1DArrayShadow => "sampler1DArrayShadow",
            BuiltinType::Sampler2DArrayShadow => "sampler2DArrayShadow",
            BuiltinType::SamplerCubeArrayShadow => "samplerCubeArrayShadow",
            BuiltinType::Texture1D => "texture1D",
            BuiltinType::Texture2D => "texture2D",
            BuiltinType::Texture3D => "texture3D",
            BuiltinType::TextureCube => "textureCube",
            BuiltinType::Texture1DArray => "texture1DArray",
            BuiltinType::Texture2DArray => "texture2DArray",
            BuiltinType::TextureCubeArray => "textureCubeArray",
            BuiltinType::Texture2DMS => "texture2DMS",
            BuiltinType::Texture2DMSArray => "texture2DMSArray",
            BuiltinType::TextureBuffer => "textureBuffer",
            BuiltinType::ITexture1D => "itexture1D",
            BuiltinType::ITexture2D => "itexture2D",
            BuiltinType::ITexture3D => "itexture3D",
            BuiltinType::ITextureCube => "itextureCube",
            BuiltinType::ITexture1DArray => "itexture1DArray",
            BuiltinType::ITexture2DArray => "itexture2DArray",
            BuiltinType::ITextureCubeArray => "itextureCubeArray",
            BuiltinType::ITexture2DMS => "itexture2DMS",
            BuiltinType::ITexture2DMSArray => "itexture2DMSArray",
            BuiltinType::ITextureBuffer => "itextureBuffer",
            BuiltinType::UTexture1D => "utexture1D",
            BuiltinType::UTexture2D => "utexture2D",
            BuiltinType::UTexture3D => "utexture3D",
            BuiltinType::UTextureCube => "utextureCube",
            BuiltinType::UTexture1DArray => "utexture1DArray",
            BuiltinType::UTexture2DArray => "utexture2DArray",
            BuiltinType::UTextureCubeArray => "utextureCubeArray",
            BuiltinType::UTexture2DMS => "utexture2DMS",
            BuiltinType::UTexture2DMSArray => "utexture2DMSArray",
            BuiltinType::UTextureBuffer => "utextureBuffer",
            BuiltinType::Sampler => "sampler",
            BuiltinType::SamplerShadow => "samplerShadow",
            BuiltinType::SubpassInput => "subpassInput",
            BuiltinType::SubpassInputMS => "subpassInputMS",
            BuiltinType::ISubpassInput => "isubpassInput",
            BuiltinType::ISubpassInputMS => "isubpassInputMS",
            BuiltinType::USubpassInput => "usubpassInput",
            BuiltinType::USubpassInputMS => "usubpassInputMS",
            BuiltinType::AccelerationStructure => "accelerationStructure",
            BuiltinType::RayQuery => "rayQuery",
        };
        f.write_str(data)
    }
}
