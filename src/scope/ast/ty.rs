use crate::parser::ast::ty::PrimitiveType;
use crate::parser::ast::{BuiltinType, PrimitivePrimitiveType};
use crate::parser::err::ParseErrType;
use crate::scope::ast::Literal;
use crate::scope::ast::expr::Expr;
use crate::scope::ast::stmt::MethodDeclStmt;
use crate::scope::{SharedScope, SymbolId};
use crate::token::TokCtx;
use itertools::Itertools;
use std::cell::RefCell;
use std::fmt::{Display, Formatter, Write};
use std::rc::Rc;

// no usages found :wilted_rose:
// what is the point of this
pub type SharedType = Rc<RefCell<Type>>;

// once tokctx isnt stupid and fat remove the Box<> cuz it should be smaller enough
// ok nvm they are just fat types cuz of vecs and just has a lot of shit in it, just keep the Box<>
#[derive(Clone, Debug)]
pub enum Type {
    // Even more specific usecase: if you use the fancy little force_unsupported_functions feature you get this type and you have to explicitly annotate the type
    // TODO: rid of this by actually doing the boring work
    Unknown,
    // ONLY used for 0 length array at initialization + void function return type
    Void,
    // ! type, only appears after type res (youd hope so, wouldnt you, max) // this spontaneously spawned comment makes me uncomfortable - max
    Never,
    Builtin(BuiltinRef),
    Primitive(PrimitiveRef),
    ArrayOf(Box<ArrayType>),
    StructRef(StructRef),
    StructDef(Box<StructDef>),
    Tuple(TupleDef),
}

impl From<BuiltinType> for Type {
    fn from(builtin: BuiltinType) -> Self {
        Type::Builtin(BuiltinRef {
            ty: builtin,
            tkn: TokCtx::empty(),
        })
    }
}

impl From<PrimitiveType> for Type {
    fn from(value: PrimitiveType) -> Self {
        Type::Primitive(PrimitiveRef {
            ty: value,
            tkn: TokCtx::empty(),
        })
    }
}

impl From<PrimitivePrimitiveType> for Type {
    fn from(value: PrimitivePrimitiveType) -> Self {
        Type::Primitive(PrimitiveRef {
            ty: value.into(),
            tkn: TokCtx::empty(),
        })
    }
}

impl Type {
    pub fn as_raw(&self) -> String {
        match self {
            Type::Unknown => "<unknown>".to_string(),
            Type::Void => "()".to_string(),
            Type::Never => "!".to_string(),
            Type::Builtin(ty) => ty.to_string(),
            Type::Primitive(ty) => ty.to_string(),
            Type::StructRef(ty) => ty.to_string(),
            Type::ArrayOf(ty) => ty.as_raw(),
            Type::Tuple(ty) => ty.as_raw(),
            Type::StructDef(st) => st.to_string(),
        }
    }

    pub fn is_struct(&self) -> bool {
        match self {
            Type::StructRef(_) | Type::StructDef(_) => true,
            _ => false,
        }
    }

    pub fn is_num(&self) -> bool {
        match self {
            Type::Primitive(p) => p.ty.single_vec_size() == Some(1) && p.ty != PrimitiveType::Bool,
            _ => false,
        }
    }

    pub fn struct_id(&self) -> Option<SymbolId> {
        match self {
            Type::StructRef(s) => Some(s.sym),
            Type::StructDef(s) => Some(s.sym),
            _ => None,
        }
    }

    pub fn try_cast_no_err(&self, right: Type) -> Self {
        if let Type::Primitive(l) = self && let Type::Primitive(r) = right {
            if l.ty.single_vec_size() == Some(1) && let Ok((l, _)) = PrimitiveType::try_cast(l.ty, r.ty) {
                return l.into();
            }
        }
        self.clone()
    }
    
    // TODO: this is only called from merge type eval, abuse this fact to allow for example ivec -> vec upcast
    pub fn try_cast(left: Type, right: Type) -> Result<(Type, Type), ParseErrType> {
        let (l, r);
        if let (Type::Primitive(ll), Type::Primitive(rr)) = (&left, &right) {
            l = ll;
            r = rr;
        } else {
            return Err(ParseErrType::InvalidImplicitCast(left, right));
        }

        let (l_ppt, r_ppt) = (l.ty.primitive_ty(), r.ty.primitive_ty());

        if l_ppt == r_ppt {
            return Ok((left, right));
        }

        match (&r.ty, l_ppt) {
            (PrimitiveType::Int, PrimitivePrimitiveType::F32) => {
                return Ok((
                    left,
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F32,
                        tkn: r.tkn.clone(),
                    }),
                ));
            }
            (PrimitiveType::UInt, PrimitivePrimitiveType::F32) => {
                return Ok((
                    left,
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F32,
                        tkn: r.tkn.clone(),
                    }),
                ));
            }
            (PrimitiveType::F32, PrimitivePrimitiveType::F64) => {
                return Ok((
                    left,
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F64,
                        tkn: r.tkn.clone(),
                    }),
                ));
            }

            // Statistically less probable
            (PrimitiveType::Int, PrimitivePrimitiveType::F64) => {
                return Ok((
                    left,
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F64,
                        tkn: r.tkn.clone(),
                    }),
                ));
            }
            (PrimitiveType::UInt, PrimitivePrimitiveType::F64) => {
                return Ok((
                    left,
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F64,
                        tkn: r.tkn.clone(),
                    }),
                ));
            }
            _ => {}
        }

        // Statistically even less probable
        match (&l.ty, r_ppt) {
            (PrimitiveType::Int, PrimitivePrimitiveType::F32) => {
                return Ok((
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F32,
                        tkn: l.tkn.clone(),
                    }),
                    right,
                ));
            }
            (PrimitiveType::UInt, PrimitivePrimitiveType::F32) => {
                return Ok((
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F32,
                        tkn: l.tkn.clone(),
                    }),
                    right,
                ));
            }
            (PrimitiveType::F32, PrimitivePrimitiveType::F64) => {
                return Ok((
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F64,
                        tkn: l.tkn.clone(),
                    }),
                    right,
                ));
            }

            // Statistically less probable
            (PrimitiveType::Int, PrimitivePrimitiveType::F64) => {
                return Ok((
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F64,
                        tkn: l.tkn.clone(),
                    }),
                    right,
                ));
            }
            (PrimitiveType::UInt, PrimitivePrimitiveType::F64) => {
                return Ok((
                    Type::Primitive(PrimitiveRef {
                        ty: PrimitiveType::F64,
                        tkn: l.tkn.clone(),
                    }),
                    right,
                ));
            }
            _ => {}
        }

        Err(ParseErrType::InvalidImplicitCast(left, right))
    }
}

impl Display for Type {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let data = match self {
            Type::Unknown => "<unknown>".to_string(),
            Type::Void => "()".to_string(),
            Type::Never => "!".to_string(),
            Type::Builtin(ty) => ty.to_string(),
            Type::Primitive(ty) => ty.to_string(),
            Type::StructRef(ty) => ty.to_string(),
            Type::ArrayOf(ty) => ty.to_string(),
            Type::Tuple(ty) => ty.to_string(),
            Type::StructDef(st) => st.to_string(),
        };

        f.write_str(&data)
    }
}

impl PartialEq for Type {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            // idk if never should be equal or not, may change in the future
            // addendum: this fixes `return { return 0; };` from failing, so true seems like a good idea
            (Type::Never, _) | (_, Type::Never) => true,
            (Type::Void, Type::Void) => true,
            (Type::Builtin(a), Type::Builtin(b)) => a == b,
            (Type::Primitive(a), Type::Primitive(b)) => a == b,
            (Type::StructRef(a), Type::StructRef(b)) => a == b,
            (Type::ArrayOf(a), Type::ArrayOf(b)) => a == b,
            (Type::Tuple(a), Type::Tuple(b)) => a == b,
            (Type::StructDef(a), Type::StructDef(b)) => a == b,
            (Type::StructDef(a), Type::StructRef(b)) => a.sym == b.sym,
            (Type::StructRef(a), Type::StructDef(b)) => a.sym == b.sym,
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PrimitiveRef {
    pub ty: PrimitiveType,
    pub tkn: TokCtx,
}

impl PartialEq for PrimitiveRef {
    fn eq(&self, other: &Self) -> bool {
        self.ty == other.ty
    }
}

impl Eq for PrimitiveRef {}

impl Display for PrimitiveRef {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        Display::fmt(&self.ty, f)
    }
}

#[derive(Clone, Debug)]
pub struct BuiltinRef {
    pub ty: BuiltinType,
    pub tkn: TokCtx,
}

impl PartialEq for BuiltinRef {
    fn eq(&self, other: &Self) -> bool {
        self.ty == other.ty
    }
}

impl Eq for BuiltinRef {}

impl Display for BuiltinRef {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        Display::fmt(&self.ty, f)
    }
}

#[derive(Clone, Debug)]
pub struct ArrayType {
    pub component: Box<Type>,
    pub brack1_tkn: TokCtx,
    pub dimension: Option<Box<Expr>>,
    pub evaluated: Option<u32>,
    pub evaluated_tok: Option<TokCtx>,
    pub brack2_tkn: TokCtx,
    pub default_size: Option<u32>,
    pub default_size_tkn: Option<TokCtx>,
    pub default_kw_tkn: Option<TokCtx>,
}

impl PartialEq for ArrayType {
    fn eq(&self, other: &Self) -> bool {
        if let Some(this_size) = self.evaluated
            && let Some(other_size) = other.evaluated
        {
            if this_size == other_size {
                if this_size == 0 {
                    &*self.component == &Type::Void
                        || &*other.component == &Type::Void
                        || self.component == other.component
                } else {
                    self.component == other.component
                }
            } else {
                false
            }
        } else {
            panic!("Hello bear, you must not use type comparisons before constants are evaluated!") // bruh why me :sob: wharrado
        }
    }
}

impl Eq for ArrayType {}

impl Display for ArrayType {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let mut data = self.component.to_string();
        data.push('[');
        if let Some(evaluated) = self.evaluated {
            data.push_str(&*evaluated.to_string());
        } else if let Some(dim) = &self.dimension {
            data.push_str(&format!("{dim:?}"));
        } else if let Some(dim) = &self.default_size {
            data.push_str(&format!("default {}", *dim));
        }
        data.push(']');
        f.write_str(&data)
    }
}

impl ArrayType {
    pub(crate) fn as_raw(&self) -> String {
        let mut data = self.component.to_string();
        data.push('[');
        if let Some(evaluated) = &self.evaluated_tok {
            data.push_str(&evaluated.get_parts().2);
        } else if let Some(evaluated) = self.evaluated {
            data.push_str(&*evaluated.to_string());
        } else if let Some(dim) = &self.dimension {
            data.push_str(&format!("{dim:?}"));
        } else if let Some(dim) = &self.default_size {
            data.push_str(&format!("default {}", *dim));
        }
        data.push(']');
        data
    }
}

#[derive(Clone, Debug)]
pub struct StructRef {
    pub sym: SymbolId,
    pub name_tkn: TokCtx,

    pub debug_name: String,
}

impl PartialEq for StructRef {
    fn eq(&self, other: &Self) -> bool {
        self.sym == other.sym
    }
}

impl Eq for StructRef {}

impl Display for StructRef {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.debug_name)
    }
}

#[derive(Clone, Debug)]
pub struct StructDef {
    pub sym: SymbolId,
    pub scope: SharedScope,
    pub methods: Vec<MethodDeclStmt>,
    pub struct_tkn: TokCtx,
    pub name_tkn: TokCtx,
    pub brace1_tkn: TokCtx,
    pub brace2_tkn: TokCtx,

    pub debug_name: String,
}

impl PartialEq for StructDef {
    fn eq(&self, other: &Self) -> bool {
        self.sym == other.sym
    }
}

impl Eq for StructDef {}

impl Display for StructDef {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.debug_name)?;
        f.write_str(" { .. }")
    }
}

#[derive(Clone, Debug)]
pub struct TupleDef {
    pub paren1_tok: TokCtx,
    pub types: Vec<(Type, Option<TokCtx>)>,
    pub paren2_tok: TokCtx,
}

impl PartialEq for TupleDef {
    fn eq(&self, other: &Self) -> bool {
        if self.types.len() == other.types.len() {
            for i in 0..self.types.len() {
                if self.types[i].0 != other.types[i].0 {
                    return false;
                }
            }
            true
        } else {
            false
        }
    }
}

impl Eq for TupleDef {}

impl Display for TupleDef {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str("(")?;
        for ((ty, tok), _) in self.types.iter().tuple_windows::<(_, _)>() {
            Display::fmt(ty, f)?;
            if tok.is_some() {
                f.write_str(", ")?;
            } else {
                f.write_str(" ")?;
            }
        }

        if !self.types.is_empty() {
            Display::fmt(&self.types.last().unwrap().0, f)?
        }

        f.write_str(")")
    }
}

impl TupleDef {
    pub(crate) fn as_raw(&self) -> String {
        let mut data = "(".to_string();
        for ((ty, tok), _) in self.types.iter().tuple_windows::<(_, _)>() {
            data.push_str(&ty.as_raw());
            if tok.is_some() {
                data.push_str(", ");
            } else {
                data.push_str(" ");
            }
        }

        if !self.types.is_empty() {
            data.push_str(&self.types.last().unwrap().0.as_raw());
        }

        data.push(')');
        data
    }
}
