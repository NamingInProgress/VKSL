use mvutils::utils::UnwrapDisplay;
use crate::args::VkslCompilerOptions;
use crate::compiler::VkslCompiler;
use crate::parser::err::ParseErr;
use crate::scope::ast::expr::Expr;
use crate::scope::ast::stmt::Stmt;
use crate::token::TokCtx;

pub mod parser;
pub mod token;
pub mod scope;
pub mod compiler;
pub mod args;

fn main() {
    // keep until TokCtx refactor is done
    println!("TokCtx: {} bytes", size_of::<TokCtx>());
    println!("Expr:   {} bytes", size_of::<Expr>());
    println!("Stmt:   {} bytes", size_of::<Stmt>());
    println!("Error:  {} bytes", size_of::<ParseErr>());

    let args = "simple.vksl -Isrc -Ishaders -O3 -o out.spv";
    let options = VkslCompilerOptions::parse(args.split_whitespace().map(ToString::to_string)).unwrapd();
    let compiler = VkslCompiler::new(options);

    compiler.compile().unwrapd();
}