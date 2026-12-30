use crate::args::VkslCompilerOptions;
use crate::compiler::VkslCompiler;
use crate::parser::err::ParseErr;
use crate::scope::ast::expr::Expr;
use crate::scope::ast::stmt::Stmt;
use crate::scope::ast::ty::Type;
use crate::token::TokCtx;
use mvutils::utils::UnwrapDisplay;

pub mod args;
pub mod compiler;
pub mod parser;
pub mod scope;
pub mod token;
pub mod utils;
pub mod iast;

fn main() {
    // keep until TokCtx refactor is done
    println!("TokCtx: {} bytes", size_of::<TokCtx>());
    println!("Expr:   {} bytes", size_of::<Expr>());
    println!("Stmt:   {} bytes", size_of::<Stmt>());
    println!("Type:   {} bytes", size_of::<Type>());
    println!("Error:  {} bytes", size_of::<ParseErr>());

    let args = "stuff.vksl -Isrc -Ishaders -O3 -fforce-const-eval -o out.spv";
    let options =
        VkslCompilerOptions::parse(args.split_whitespace().map(ToString::to_string)).unwrapd();
    let compiler = VkslCompiler::new(options);

    compiler.compile().unwrapd();
}
