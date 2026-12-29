use crate::parser::Parser;
use crate::parser::TokenType;
use crate::parser::ast::stmt::Stmt;
use crate::parser::ast::ty::{
    ArrayType, PathType, PrimitiveType, SingleType, StructType, TupleType, Type,
};
use crate::parser::ast::{BuiltinType, Ident};
use crate::parser::err::{ParseErr, ParseErrType};
use crate::token::{Keyword, TokCtx, Token};
use crate::{T, Te, parser};
use itertools::Itertools;
use mvutils::enum_val;
use std::str::FromStr;

pub struct NTD {
    pub name: Ident,
    pub ty: Option<Type>,
    pub colon_tk: Option<TokCtx>,
}

// TODO: ENUMIZE
pub const ALLOWS_DEFAULT_TYPES: [&str; 106] = [
    "image1D",
    "image2D",
    "image3D",
    "imageCube",
    "sampler1D",
    "sampler2D",
    "sampler3D",
    "samplerCube",
    "isampler1D",
    "isampler2D",
    "isampler3D",
    "isamplerCube",
    "image1DArray",
    "image2DArray",
    "imageCubeArray",
    "image2DMS",
    "image2DMSArray",
    "imageBuffer",
    "iimage1D",
    "iimage2D",
    "iimage3D",
    "iimageCube",
    "iimage1DArray",
    "iimage2DArray",
    "iimageCubeArray",
    "iimage2DMS",
    "iimage2DMSArray",
    "iimageBuffer",
    "uimage1D",
    "uimage2D",
    "uimage3D",
    "uimageCube",
    "uimage1DArray",
    "uimage2DArray",
    "uimageCubeArray",
    "uimage2DMS",
    "uimage2DMSArray",
    "uimageBuffer",
    "sampler1DArray",
    "sampler2DArray",
    "samplerCubeArray",
    "sampler2DMS",
    "sampler2DMSArray",
    "samplerBuffer",
    "isampler1DArray",
    "isampler2DArray",
    "isamplerCubeArray",
    "isampler2DMS",
    "isampler2DMSArray",
    "isamplerBuffer",
    "usampler1D",
    "usampler2D",
    "usampler3D",
    "usamplerCube",
    "usampler1DArray",
    "usampler2DArray",
    "usamplerCubeArray",
    "usampler2DMS",
    "usampler2DMSArray",
    "usamplerBuffer",
    "sampler1DShadow",
    "sampler2DShadow",
    "samplerCubeShadow",
    "sampler1DArrayShadow",
    "sampler2DArrayShadow",
    "samplerCubeArrayShadow",
    "texture1D",
    "texture2D",
    "texture3D",
    "textureCube",
    "texture1DArray",
    "texture2DArray",
    "textureCubeArray",
    "texture2DMS",
    "texture2DMSArray",
    "textureBuffer",
    "itexture1D",
    "itexture2D",
    "itexture3D",
    "itextureCube",
    "itexture1DArray",
    "itexture2DArray",
    "itextureCubeArray",
    "itexture2DMS",
    "itexture2DMSArray",
    "itextureBuffer",
    "utexture1D",
    "utexture2D",
    "utexture3D",
    "utextureCube",
    "utexture1DArray",
    "utexture2DArray",
    "utextureCubeArray",
    "utexture2DMS",
    "utexture2DMSArray",
    "utextureBuffer",
    "sampler",
    "samplerShadow",
    "subpassInput",
    "subpassInputMS",
    "isubpassInput",
    "isubpassInputMS",
    "usubpassInput",
    "usubpassInputMS",
    "accelerationStructure",
    "rayQuery",
];

#[derive(Debug, Copy, Clone, Default, Eq, PartialEq)]
pub enum DefaultRuleset {
    #[default]
    Prohibit,
    PartialStrong,
    PartialWeak,
    Full,
}

impl DefaultRuleset {
    fn downgrade(self) -> Self {
        match self {
            DefaultRuleset::PartialStrong => DefaultRuleset::PartialWeak,
            d => d,
        }
    }
}

impl<I: Iterator<Item = char>> Parser<I> {
    pub fn parse_name_type_def_single(
        &mut self,
        needs_type: bool,
        default_ruleset: DefaultRuleset,
    ) -> parser::Result<NTD> {
        Ok(self
            .parse_name_type_def(needs_type, default_ruleset, false)?
            .into_iter()
            .next()
            .expect("parse name type def makes sure ts exists"))
    }

    pub fn parse_name_type_def(
        &mut self,
        needs_type: bool,
        default_ruleset: DefaultRuleset,
        allow_multiple: bool,
    ) -> parser::Result<Vec<NTD>> {
        let mut names = vec![];

        loop {
            names.push(self.expect_ident()?);
            let t = self.unwrap_peek()?;
            match &t.ty {
                TokenType::Comma => {
                    self.unwrap_next()?;
                }
                TokenType::Colon => {
                    self.unwrap_next()?;
                    let ty = self.parse_type(default_ruleset)?;

                    if !allow_multiple && names.len() > 1 {
                        let converted_lines =
                            names.into_iter().map(|n| format!("\t{n}: {ty}")).join("\n");
                        let hint = format!(
                            "multiple names per type not allowed here! Consider splitting into separate definitions:\n{converted_lines}"
                        );
                        return Err(self.token_err_with_hint(
                            ParseErrType::NoMultipleNamesPerType,
                            t.ctx,
                            hint,
                        ));
                    }

                    return Ok(names
                        .into_iter()
                        .map(|name| NTD {
                            name,
                            ty: Some(ty.clone()),
                            colon_tk: Some(t.ctx.clone()),
                        })
                        .collect::<Vec<_>>());
                }
                _ => {
                    if needs_type {
                        let field_names = names.into_iter().map(|i| i.val).join(", ");
                        let e = self.token_err_with_hint(ParseErrType::MissingType, t.ctx, format!("type annotation required here! Consider adding a type: `{field_names}: <type>`"));
                        return Err(e);
                    }
                    break;
                }
            }
        }

        Ok(names
            .into_iter()
            .map(|name| NTD {
                name,
                ty: None,
                colon_tk: None,
            })
            .collect::<Vec<_>>())
    }

    pub fn parse_type(&mut self, mut default_ruleset: DefaultRuleset) -> parser::Result<Type> {
        let tok = self.unwrap_peek()?;
        let base = match tok.ty {
            TokenType::Ident(start)
                if matches!(self.peek_token()?, Some(Token { ty: T!(.), .. })) =>
            {
                self.unwrap_next()?;
                let mut all = vec![Ident {
                    val: start,
                    tkn: tok.ctx,
                }];
                let mut dot_tkns = vec![];
                while let Some(Token { ty: T!(.), ctx }) = self.peek_token()? {
                    self.unwrap_next()?;
                    let ident = self.expect_ident()?;
                    all.push(ident);
                    dot_tkns.push(ctx);
                }
                let mut iter = all.into_iter().rev();
                let name = iter.next().expect("We had at least 1 up here");
                let parts = iter.rev().collect::<Vec<_>>();
                Type::PathType(PathType {
                    path_parts: parts,
                    dot_tkns,
                    name,
                })
            }
            TokenType::Ident(ident) => {
                let tok = self.unwrap_next()?;
                if let Ok(prim) = PrimitiveType::from_str(&ident) {
                    default_ruleset = default_ruleset.downgrade();
                    Type::Primitive(prim, tok.ctx)
                } else if let Ok(builtin) = BuiltinType::from_str(&ident) {
                    // apparently we dont downgrade here, i dont know why, i just changed the code and kept this in and i hope its fine
                    Type::BuiltinType(builtin, tok.ctx)
                } else {
                    default_ruleset = default_ruleset.downgrade();
                    Type::SingleType(SingleType {
                        name: ident,
                        tkn: tok.ctx,
                    })
                }
            }
            TokenType::Keyword(Keyword::Struct) => {
                default_ruleset = default_ruleset.downgrade();
                let strct = self.parse_struct(default_ruleset)?;
                let strct = enum_val!(Stmt, strct, Struct);
                Type::StructDef(StructType {
                    inner: Box::new(strct),
                })
            }
            T!('(') => {
                let paren1_tok = self.unwrap_next()?;
                let types =
                    self.parse_punctuated(T!(,), T!(')'), false, |p| p.parse_type(default_ruleset));
                let types = types.try_collect()?;
                let paren2_tok = self.expect_next(Te!(')'))?;
                Type::TupleOf(TupleType {
                    paren1_tok: paren1_tok.ctx,
                    types,
                    paren2_tok: paren2_tok.ctx,
                })
            }
            _ => {
                let e = ParseErr {
                    ty: ParseErrType::UnexpectedToken(tok.clone(), Te!(ID struct)),
                    ctx: tok.ctx,
                    hint: Some("consider using different tokens to build a valid type! Read the specification for details. Maybe use the type `uint`?".to_string()),
                };
                return Err(e);
            }
        };

        self.handle_type(base, default_ruleset)
    }

    fn handle_type(&mut self, ty: Type, default_ruleset: DefaultRuleset) -> parser::Result<Type> {
        if let Some(tok) = self.peek_token()? {
            if tok.ty == TokenType::LBracket {
                self.unwrap_next()?;
                let (dim, default_size, default_kw_tkn, default_size_tkn) = if let Some(maybe_num) =
                    self.peek_token()?
                {
                    match maybe_num.ty {
                        T!(']') => {
                            if matches!(
                                default_ruleset,
                                DefaultRuleset::Full | DefaultRuleset::PartialStrong
                            ) {
                                return Err(ParseErr {
                                    ty: ParseErrType::ArraySizeRequired(true),
                                    ctx: maybe_num.ctx,
                                    hint: Some(format!(
                                        "Add a definite array size, or specify a default size for the runtime size array: `{ty}[default 10]`"
                                    )),
                                });
                            } else if matches!(default_ruleset, DefaultRuleset::PartialWeak) {
                                return Err(ParseErr {
                                    ty: ParseErrType::ArraySizeRequired(false),
                                    ctx: maybe_num.ctx,
                                    hint: Some(format!("Add a definite array size: `{ty}[10]`")),
                                });
                            }
                            (None, None, None, None)
                        }
                        TokenType::Ident(i)
                            if default_ruleset != DefaultRuleset::Prohibit && i == "default" =>
                        {
                            let default = self.unwrap_next()?.ctx;
                            let (num, ctx) = self.expect_non_negative_int()?;
                            if default_ruleset == DefaultRuleset::PartialWeak {
                                return Err(ParseErr {
                                    ty: ParseErrType::DefaultNotAllowed,
                                    ctx: default,
                                    hint: Some(format!(
                                        "remove the `default` keyword from the array length: `{ty}[{num}]`"
                                    )),
                                });
                            }
                            (None, Some(num), Some(default), Some(ctx))
                        }
                        _ => (Some(Box::new(self.parse_expr()?)), None, None, None),
                    }
                } else {
                    (None, None, None, None)
                };

                let brack2_tkn = self.expect_next(Te![']'])?;
                return self.handle_type(
                    Type::ArrayOf(ArrayType {
                        component: Box::new(ty),
                        brack1_tkn: tok.ctx,
                        dimension: dim,
                        brack2_tkn: brack2_tkn.ctx,
                        default_size,
                        default_size_tkn,
                        default_kw_tkn,
                    }),
                    default_ruleset,
                );
            }
        }

        Ok(ty)
    }
}
