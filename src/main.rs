use mvutils::utils::UnwrapDisplay;
use crate::compiler::{VkslCompiler, VkslCompilerOptions};
use crate::parser::err::ParseErr;
use crate::scope::ast::expr::Expr;
use crate::scope::ast::stmt::Stmt;
use crate::token::TokCtx;

pub mod parser;
pub mod token;
pub mod scope;
pub mod compiler;

fn main() {
    // keep until TokCtx refactor is done
    println!("TokCtx: {} bytes", size_of::<TokCtx>());
    println!("Expr:   {} bytes", size_of::<Expr>());
    println!("Stmt:   {} bytes", size_of::<Stmt>());
    println!("Error:  {} bytes", size_of::<ParseErr>());

    let compiler = VkslCompiler::new(VkslCompilerOptions {
        input: "stuff.vksl".into(),
        output: "out.spv".into(),
        include: vec!["src".into(), "shaders".into()],
    });

    compiler.compile().unwrapd();
}