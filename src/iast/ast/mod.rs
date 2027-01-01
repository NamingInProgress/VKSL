use crate::iast::ast::stmt::IStmt;
use crate::iast::lower::IAstCreator;
use crate::scope::SymbolId;
use crate::scope::ast::Literal;

pub mod stmt;
pub mod expr;
pub mod ty;

// the I in VKSL is for intermediate
pub type IAst = Vec<IStmt>;

#[derive(Clone, Debug)]
pub enum ILiteral {
    BoolLit(bool),
    IntLit(i32),
    UIntLit(u32),
    FloatLit(f32),
    DoubleLit(f64),

    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    IVec2([i32; 2]),
    IVec3([i32; 3]),
    IVec4([i32; 4]),
    BVec2([bool; 2]),
    BVec3([bool; 3]),
    BVec4([bool; 4]),
    DVec2([f64; 2]),
    DVec3([f64; 3]),
    DVec4([f64; 4]),
    UVec2([u32; 2]),
    UVec3([u32; 3]),
    UVec4([u32; 4]),
    Mat2([[f32; 2]; 2]),
    Mat3([[f32; 3]; 3]),
    Mat4([[f32; 4]; 4]),
    Mat2x3([[f32; 2]; 3]),
    Mat2x4([[f32; 2]; 4]),
    Mat3x2([[f32; 3]; 2]),
    Mat3x4([[f32; 3]; 4]),
    Mat4x2([[f32; 4]; 2]),
    Mat4x3([[f32; 4]; 3]),
    DMat2([[f64; 2]; 2]),
    DMat3([[f64; 3]; 3]),
    DMat4([[f64; 4]; 4]),
    DMat2x3([[f64; 2]; 3]),
    DMat2x4([[f64; 2]; 4]),
    DMat3x2([[f64; 3]; 2]),
    DMat3x4([[f64; 3]; 4]),
    DMat4x2([[f64; 4]; 2]),
    DMat4x3([[f64; 4]; 3]),

    ArrayLit(Vec<ILiteral>),
    StructLit {
        items: Vec<(SymbolId, ILiteral)>,
        ty: SymbolId
    },
}

impl<'compiler> IAstCreator<'compiler> {
    pub fn from_old_bad_literal_grrr(&self, lit: Literal) -> ILiteral {
        match lit {
            Literal::BoolLit(a) => ILiteral::BoolLit(a),
            Literal::IntLit(a) => ILiteral::IntLit(a),
            Literal::UIntLit(a) => ILiteral::UIntLit(a),
            Literal::FloatLit(a) => ILiteral::FloatLit(a),
            Literal::DoubleLit(a) => ILiteral::DoubleLit(a),
            Literal::Vec2(a) => ILiteral::Vec2(a),
            Literal::Vec3(a) => ILiteral::Vec3(a),
            Literal::Vec4(a) => ILiteral::Vec4(a),
            Literal::IVec2(a) => ILiteral::IVec2(a),
            Literal::IVec3(a) => ILiteral::IVec3(a),
            Literal::IVec4(a) => ILiteral::IVec4(a),
            Literal::BVec2(a) => ILiteral::BVec2(a),
            Literal::BVec3(a) => ILiteral::BVec3(a),
            Literal::BVec4(a) => ILiteral::BVec4(a),
            Literal::DVec2(a) => ILiteral::DVec2(a),
            Literal::DVec3(a) => ILiteral::DVec3(a),
            Literal::DVec4(a) => ILiteral::DVec4(a),
            Literal::UVec2(a) => ILiteral::UVec2(a),
            Literal::UVec3(a) => ILiteral::UVec3(a),
            Literal::UVec4(a) => ILiteral::UVec4(a),
            Literal::Mat2(a) => ILiteral::Mat2(a),
            Literal::Mat3(a) => ILiteral::Mat3(a),
            Literal::Mat4(a) => ILiteral::Mat4(a),
            Literal::Mat2x3(a) => ILiteral::Mat2x3(a),
            Literal::Mat2x4(a) => ILiteral::Mat2x4(a),
            Literal::Mat3x2(a) => ILiteral::Mat3x2(a),
            Literal::Mat3x4(a) => ILiteral::Mat3x4(a),
            Literal::Mat4x2(a) => ILiteral::Mat4x2(a),
            Literal::Mat4x3(a) => ILiteral::Mat4x3(a),
            Literal::DMat2(a) => ILiteral::DMat2(a),
            Literal::DMat3(a) => ILiteral::DMat3(a),
            Literal::DMat4(a) => ILiteral::DMat4(a),
            Literal::DMat2x3(a) => ILiteral::DMat2x3(a),
            Literal::DMat2x4(a) => ILiteral::DMat2x4(a),
            Literal::DMat3x2(a) => ILiteral::DMat3x2(a),
            Literal::DMat3x4(a) => ILiteral::DMat3x4(a),
            Literal::DMat4x2(a) => ILiteral::DMat4x2(a),
            Literal::DMat4x3(a) => ILiteral::DMat4x3(a),
            Literal::ArrayLit { items, .. } => 
                ILiteral::ArrayLit(items.into_iter().map(|x| self.from_old_bad_literal_grrr(x)).collect()),
            Literal::TupleLit { items, ty } => {
                // let 
                // ILiteral::StructLit {
                //     items,
                //     ty: self.tuple_to_sym()
                // }
                todo!()
            },
            Literal::StructLit { items, ty } => todo!(),
        }
    }
}