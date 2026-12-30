use crate::args::VkslCompilerOptions;
use crate::parser;
use crate::parser::Parser;
use crate::parser::ast::{ExtensionStmt, IncludeFlavour, IncludeStmt};
use crate::parser::err::{ParseErr, ParseErrType};
use crate::scope::const_eval::ConstEval;
use crate::scope::type_res::ITypeResolver;
use crate::scope::{const_eval, name_res, struct_res};
use crate::token::TokCtx;
use crate::token::tokenizer::Tokenizer;
use mvutils::utils::TetrahedronOp;
use mvutils::version::Version;
use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use crate::scope::walker_runner_res::WalkerRunner;

#[macro_export]
macro_rules! critical_error {
    () => {
        panic!("critical error: {}:{}", file!(), line!())
    };
}

pub const VERSION: Version = Version::new(0, 0, 1, 0);

pub struct VkslCompiler {
    pub options: VkslCompilerOptions,
    pub included: HashSet<PathBuf>,
    pub queue: VecDeque<PathBuf>,
    pub extensions: Vec<ExtensionStmt>,
}

impl VkslCompiler {
    pub fn new(options: VkslCompilerOptions) -> Self {
        Self {
            options,
            included: HashSet::new(),
            queue: VecDeque::new(),
            extensions: vec![],
        }
    }

    pub fn compile(mut self) -> parser::Result<()> {
        let input = std::path::absolute(self.options.input.clone()).map_err(Self::io_err)?;

        let canonical_path = input.canonicalize().map_err(Self::io_err)?;
        self.included.insert(canonical_path);

        let (mut structs, mut ast) = self.process_file(input)?;

        while !self.queue.is_empty() {
            let next = self.queue.pop_front().unwrap();
            let (mut extra_structs, mut extra_ast) = self.process_file(next)?;
            structs.append(&mut extra_structs);
            ast.append(&mut extra_ast);
        }

        for extension in self.extensions.drain(..) {
            if let Err((e, b)) = self
                .options
                .features
                .set(&extension.extension.val, extension.value)
            {
                return Err(ParseErr {
                    ty: ParseErrType::ExtensionErr(e),
                    ctx: b.yn(extension.value_tkn, extension.extension.tkn),
                    hint: Some(
                        b.yn(
                            "consider removing conflicting duplicate `extension` statement",
                            "consider removing non-existing `extension` statement",
                        )
                        .to_string(),
                    ),
                });
            }
        }

        if self
            .options
            .features
            .force_unsupported_functions
            .state(false)
        {
            eprintln!(
                "WARNING: `force_unsupported_functions` is enabled, this will assume you know what you are doing, you must always save the result of these function calls into a variable with a known type!"
            );
        }

        structs.append(&mut ast);
        let mut ast = structs;

        let global_scope = struct_res::handle_ast(&mut ast)?;
        let ast = name_res::conv_ast(ast, global_scope.clone())?;

        let mut const_eval = ConstEval::new(&mut self);
        let mut const_evaled = const_eval.handle(ast, &global_scope)?;
        drop(const_eval);

        // type eval

        let mut type_eval = ITypeResolver::new(&mut self);
        type_eval.resolve_types(&mut const_evaled, &global_scope)?;
        drop(type_eval);
        
        let mut walker_runner = WalkerRunner::new(&mut self);
        let calls = walker_runner.handle(&mut const_evaled, &global_scope)?;

        for stmt in const_evaled {
            println!("{stmt:#?}");
        }

        println!("=======");
        let g = global_scope.borrow();
        println!("{:#?}", g.symbols);

        Ok(())
    }

    fn process_file(
        &mut self,
        path: PathBuf,
    ) -> parser::Result<(parser::ast::Ast, parser::ast::Ast)> {
        let mut buffer = String::new();
        let parent_dir = path
            .parent()
            .expect("Path is a file thus has a parent")
            .to_path_buf();
        File::open(path.clone())
            .map_err(Self::io_err)?
            .read_to_string(&mut buffer)
            .map_err(Self::io_err)?;
        let tokens = Tokenizer::new(buffer.chars(), Some(path));
        let parser = Parser::new(tokens);
        let (structs, ast, includes, mut extensions) = parser.parse()?;
        self.extensions.append(&mut extensions);

        self.process_includes(includes, parent_dir)?;

        Ok((structs, ast))
    }

    fn process_includes(
        &mut self,
        includes: Vec<IncludeStmt>,
        parent: PathBuf,
    ) -> parser::Result<()> {
        for include in includes {
            match include.flavour {
                IncludeFlavour::Local => {
                    let mut path = parent.clone();
                    path.push(include.path.clone());
                    let absolute_path = std::path::absolute(path).map_err(Self::io_err)?;
                    if !absolute_path.is_file() {
                        return Err(ParseErr {
                            ty: ParseErrType::IncludeNotFound(include.path),
                            ctx: include.path_tkn,
                            hint: None,
                        });
                    }

                    // hopefully means that symlinks to the same file arent included twice despite having different paths
                    let canonical_path = absolute_path.canonicalize().map_err(Self::io_err)?;

                    if self.included.insert(canonical_path) {
                        self.queue.push_back(absolute_path);
                    }
                }
                IncludeFlavour::Includes => {
                    let mut found = false;

                    for include_dir in &self.options.include {
                        let mut path = include_dir.clone();
                        path.push(include.path.clone());
                        let absolute_path = std::path::absolute(path).map_err(Self::io_err)?;
                        if !absolute_path.is_file() {
                            continue;
                        }

                        found = true;
                        let canonical_path = absolute_path.canonicalize().map_err(Self::io_err)?;

                        if self.included.insert(canonical_path) {
                            self.queue.push_back(absolute_path);
                        }
                        break;
                    }

                    if !found {
                        return Err(ParseErr {
                            ty: ParseErrType::IncludeNotFound(include.path),
                            ctx: include.path_tkn,
                            hint: None,
                        });
                    }
                }
            }
        }
        Ok(())
    }

    fn io_err(e: std::io::Error) -> ParseErr {
        ParseErr {
            ty: ParseErrType::IoError(Arc::new(e)),
            ctx: TokCtx::empty(),
            hint: None,
        }
    }
}
