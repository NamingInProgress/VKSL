use crate::iast::ast::stmt::IStmt;
use crate::scope::SymbolId;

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