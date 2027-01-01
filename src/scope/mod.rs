pub mod ast;
pub mod builtins;
pub mod const_eval;
pub mod name_res;
pub mod old;
pub mod struct_res;
pub mod type_res;
pub mod walker_runner_res;

use crate::parser;
use crate::parser::ast::UniformType;
use crate::parser::err::{ParseErr, ParseErrType};
use crate::parser::mods::ResMods;
use crate::parser::types::ALLOWS_DEFAULT_TYPES;
use crate::scope::ast::Ident;
use crate::scope::ast::expr::{Expr, LitExpr};
use crate::scope::ast::ty::Type;
use crate::token::TokCtx;
use itertools::Itertools;
use mvutils::unsafe_utils::DangerousCell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::{Debug, Formatter};
use std::rc::Rc;

pub type SharedScope = Rc<RefCell<ResolvedScope>>;
// SAFETY: name, struct and const passes must be run single-threaded for each file
// we always check visiting state before mutating
// reason for unsafe: need to extract data for error message if accessed again while being mutated
// will instantly return error and do no more processing if this ever happens (therefore no data races)
pub type SharedSymbol = Rc<DangerousCell<Symbol>>;
pub type SymbolTable = Rc<RefCell<HashMap<SymbolId, SharedSymbol>>>;
pub type SpeciesTable = Rc<RefCell<HashMap<SymbolId, SymbolSpecies>>>;

pub const COUNTER_ID: &str = "SymbolId";

#[derive(Clone)]
pub struct ResolvedScope {
    parent: Option<SharedScope>,
    pub symbols: SymbolTable,
    pub species: SpeciesTable,
    by_name: HashMap<String, SymbolId>,
    access_id: SymbolId,
}

impl ResolvedScope {
    pub fn global() -> SharedScope {
        Rc::new(RefCell::new(Self {
            access_id: mvutils::utils::next_id(COUNTER_ID),
            parent: None,
            symbols: Rc::new(RefCell::new(HashMap::new())),
            species: Rc::new(RefCell::new(HashMap::new())),
            by_name: HashMap::new(),
        }))
    }

    pub fn with_parent(parent: SharedScope) -> SharedScope {
        let symbols = parent.borrow().symbols.clone();
        let species = parent.borrow().species.clone();
        let access_id = parent.borrow().access_id;
        Rc::new(RefCell::new(Self {
            parent: Some(parent),
            symbols,
            species,
            by_name: HashMap::new(),
            access_id,
        }))
    }
}

impl Debug for ResolvedScope {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result<(), std::fmt::Error> {
        // Debug::fmt(&self.by_name, f)
        f.write_str("<scope>")
    }
}

#[derive(Copy, Clone, Debug)]
pub enum SymbolSpecies {
    Ident,
    Type,
    Fn,
    FnOrType,
}

impl PartialEq for SymbolSpecies {
    fn eq(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (SymbolSpecies::Ident, SymbolSpecies::Ident)
                | (SymbolSpecies::Type, SymbolSpecies::Type)
                | (SymbolSpecies::Fn, SymbolSpecies::Fn)
                | (SymbolSpecies::FnOrType, SymbolSpecies::FnOrType)
                | (SymbolSpecies::FnOrType, SymbolSpecies::Fn)
                | (SymbolSpecies::FnOrType, SymbolSpecies::Type)
                | (SymbolSpecies::Type, SymbolSpecies::FnOrType)
                | (SymbolSpecies::Fn, SymbolSpecies::FnOrType)
        )
    }
}

impl Eq for SymbolSpecies {}

impl ResolvedScope {
    pub fn insert_symbol(&self, id: SymbolId, symbol: SharedSymbol) {
        let mut guard = self.symbols.borrow_mut();
        guard.insert(id, symbol);
    }

    fn collect_all(&self, species: SymbolSpecies) -> Vec<String> {
        let base = self.by_name.iter().filter_map(|(k, v)| {
            let sym = self.get_symbol_safe(*v);
            let Some(sym) = sym else {
                return if matches!(species, SymbolSpecies::Type | SymbolSpecies::Fn) {
                    Some(k.clone())
                } else {
                    None
                };
            };
            match sym.get() {
                Symbol::Variable(_) if species == SymbolSpecies::Ident => Some(k.clone()),
                Symbol::Function(_) if species == SymbolSpecies::Fn => Some(k.clone()),
                Symbol::Struct(_) if species == SymbolSpecies::Type => Some(k.clone()),
                Symbol::Field(_) if species == SymbolSpecies::Ident => Some(k.clone()),
                Symbol::Uniform(_) if species == SymbolSpecies::Ident => Some(k.clone()),
                Symbol::PushConstant(_) if species == SymbolSpecies::Ident => Some(k.clone()),
                Symbol::Input(_) if species == SymbolSpecies::Ident => Some(k.clone()),
                Symbol::Output(_) if species == SymbolSpecies::Ident => Some(k.clone()),
                Symbol::Provide(_) if species == SymbolSpecies::Ident => Some(k.clone()),
                _ => None,
            }
        });
        if let Some(parent) = &self.parent {
            let guard = parent.borrow();
            base.chain(guard.collect_all(species)).collect_vec()
        } else {
            base.collect_vec()
        }
    }

    fn get_score(target: &str, test: &str) -> u32 {
        let mut score = 0;
        let mut c1i = target.chars();
        let mut c2i = test.chars();
        while let Some(c1) = c1i.next()
            && let Some(c2) = c2i.next()
        {
            score += (c1 as i32 - c2 as i32).abs() as u32;
        }

        while let Some(_) = c1i.next() {
            score += 26;
        }
        while let Some(_) = c2i.next() {
            score += 26;
        }

        score
    }

    fn find_closest_match(&self, name: &str, species: SymbolSpecies) -> Option<String> {
        self.collect_all(species)
            .into_iter()
            .min_by_key(|s| Self::get_score(name, s))
    }

    pub fn resolve_symbol_id(
        &self,
        name: &impl SymbolName,
        species: SymbolSpecies,
    ) -> parser::Result<SymbolId> {
        let s = name.get_name();

        if species == SymbolSpecies::Type && ALLOWS_DEFAULT_TYPES.contains(&s.as_str()) {
            return Ok(self.access_id);
        }

        match self.by_name.get(s) {
            None => {
                if let Some(parent) = &self.parent {
                    let parent_guard = parent.borrow();
                    parent_guard.resolve_symbol_id(name, species)
                } else {
                    let mut hint = self.find_closest_match(s, species);

                    let err_kind = if species == SymbolSpecies::Type {
                        ParseErrType::UnknownType(s.clone())
                    } else {
                        ParseErrType::UnknownIdent(s.clone())
                    };

                    hint = hint.map(|m| format!("did you perhaps mean `{m}`?"));

                    Err(ParseErr {
                        ty: err_kind,
                        ctx: name.get_error_token(),
                        hint,
                    })
                }
            }
            Some(id) => {
                let found_species = self.species.borrow().get(id).cloned();
                debug_assert!(found_species.is_some());

                if let Some(found) = found_species {
                    if found != species {
                        return if let Some(parent) = &self.parent {
                            let parent_guard = parent.borrow();
                            parent_guard.resolve_symbol_id(name, species)
                        } else {
                            let mut hint = self.find_closest_match(s, species);

                            let err_kind = if species == SymbolSpecies::Type {
                                ParseErrType::UnknownType(s.clone())
                            } else {
                                ParseErrType::UnknownIdent(s.clone())
                            };

                            hint = hint.map(|m| format!("did you perhaps mean `{m}`?"));

                            Err(ParseErr {
                                ty: err_kind,
                                ctx: name.get_error_token(),
                                hint,
                            })
                        };
                    }
                }
                Ok(*id)
            }
        }
    }

    pub fn resolve_symbol(
        &self,
        name: &impl SymbolName,
        species: SymbolSpecies,
    ) -> parser::Result<SharedSymbol> {
        let id = self.resolve_symbol_id(name, species)?;
        Ok(self.get_symbol(id))
    }

    pub fn get_symbol(&self, id: SymbolId) -> SharedSymbol {
        let guard = self.symbols.borrow();
        guard.get(&id).expect("Critical parser bug").clone()
    }

    pub fn get_symbol_safe(&self, id: SymbolId) -> Option<SharedSymbol> {
        let guard = self.symbols.borrow();
        guard.get(&id).cloned()
    }

    pub fn get_species(&self, id: SymbolId) -> Option<SymbolSpecies> {
        self.species.borrow().get(&id).cloned()
    }
}

pub type SymbolId = u64;

#[derive(Clone, Debug)]
pub enum Symbol {
    Variable(VarSym),
    Function(FnSym),
    FnParam(FnParamSym),
    Struct(StructSym),
    Field(FieldSym),
    Uniform(UniformSym),
    PushConstant(VarSym),
    Input(VarSym),
    Output(VarSym),
    Provide(VarSym),
}

#[derive(Clone, Debug)]
pub struct VarSym {
    pub id: SymbolId,
    pub kw_tkn: TokCtx,
    pub name: Ident,
    pub colon_tkn: Option<TokCtx>,
    pub ty: Option<Type>,
    pub eq_tkn: Option<TokCtx>,
    pub init: Option<Expr>,
    pub mods: ResMods,
    pub semi_tkn: TokCtx,
    pub cnst: bool,
    pub scope: SharedScope,

    pub is_currently_being_visited: bool,
    pub initialized: bool,
    pub constant: Option<LitExpr>,
}

#[derive(Eq, PartialEq, Default, Debug, Clone)]
pub struct Accesses {
    uniform: bool,
    push_constant: bool,
    input: bool,
    provide_r: bool,
    provide_w: bool,
    output: bool,
}


#[derive(Clone, Debug)]
pub struct FnSym {
    pub id: SymbolId,
    pub fn_tkn: TokCtx,
    pub name: Ident,
    pub l_paren: TokCtx,
    pub params: Vec<SymbolId>,
    pub r_paren: TokCtx,
    pub arrow_tkn: Option<TokCtx>,
    pub return_type: Type,
    pub on_struct: bool,
    pub writes_this: bool,
    pub scope: SharedScope,
    pub accesses: Accesses,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
pub enum FnParamFlavour {
    #[default]
    In,
    // currently unused since we dont want to do a lot of rewriting rn, but should exist for later
    Out,
    InOut,
}

impl FnParamFlavour {
    pub fn is_read(&self) -> bool {
        matches!(self, FnParamFlavour::In | FnParamFlavour::InOut)
    }

    pub fn is_write(&self) -> bool {
        matches!(self, FnParamFlavour::Out | FnParamFlavour::InOut)
    }
}

#[derive(Clone, Debug)]
pub struct FnParamSym {
    pub id: SymbolId,
    pub name: Ident,
    pub colon_tkn: TokCtx,
    pub ty: Type,
    pub comma_tkn: Option<TokCtx>,

    pub flavour: FnParamFlavour,
    // im genuinely gonna forget shit i need more comments
    // this is only used by walker runner to keep track of the currently not existing out fields to make
    // my life easier when the inevitable time comes to add them
    pub was_assigned: bool,
}

#[derive(Clone, Debug)]
pub struct StructSym {
    pub id: SymbolId,
    pub internal_scope: SharedScope,
    pub name: Ident,
    pub brace1_tkn: TokCtx,
    pub fields: Vec<SymbolId>,
    pub methods: Vec<SymbolId>,
    pub brace2_tkn: TokCtx,

    pub is_currently_being_visited: bool,
    pub resolved_fields: Option<HashMap<String, (Type, SymbolId)>>,
}

#[derive(Clone, Debug)]
pub struct UniformSym {
    pub uniform_tkn: TokCtx,
    pub name: Ident,
    pub ty: Type,

    pub set_tkn: TokCtx,
    pub set_eq_tkn: TokCtx,
    pub set_lit_tkn: TokCtx,
    pub set: u32,

    pub binding_tkn: TokCtx,
    pub binding_eq_tkn: TokCtx,
    pub binding_lit_tkn: TokCtx,
    pub binding: u32,
    pub mods: ResMods,
    pub uniform_type: UniformType,
    pub semi_tkn: TokCtx,
}

#[derive(Clone, Debug)]
pub struct FieldSym {
    pub name: Ident,
    pub colon_tkn: TokCtx,
    pub ty: Type,
    pub semi_tkn: TokCtx,
}

pub trait SymbolName {
    fn get_name(&self) -> &String;
    fn get_error_token(&self) -> TokCtx;
}

#[macro_export]
macro_rules! symbol {
    (($scope:ident => $sym:expr) as $target:ident, $name:ident => $code:block) => {{
        #[allow(unused_imports)]
        use crate::scope::ResolvedScope;
        #[allow(unused_imports)]
        use crate::scope::SharedSymbol;
        #[allow(unused_imports)]
        use crate::scope::Symbol;
        #[allow(unused_imports)]
        use core::cell::RefCell;
        #[allow(unused_imports)]
        use mvutils::enum_val_ref;

        let shared_sym: SharedSymbol = $scope.borrow().get_symbol($sym);
        let data = shared_sym.get();
        let $name = enum_val_ref!(Symbol, data, $target);
        $code
    }};
    (($scope:ident => $sym:expr) as mut $target:ident, $name:ident => $code:block) => {{
        #[allow(unused_imports)]
        use crate::scope::ResolvedScope;
        #[allow(unused_imports)]
        use crate::scope::SharedSymbol;
        #[allow(unused_imports)]
        use crate::scope::Symbol;
        #[allow(unused_imports)]
        use core::cell::RefCell;
        #[allow(unused_imports)]
        use mvutils::enum_val_ref_mut;

        let shared_sym: SharedSymbol = $scope.borrow().get_symbol($sym);
        let data = shared_sym.get_mut();
        let $name = enum_val_ref_mut!(Symbol, data, $target);
        $code
    }};

    (($scope:ident => $sym:expr) try as $target:ident, $name:ident => $code:block) => {{
        #[allow(unused_imports)]
        use crate::scope::ResolvedScope;
        #[allow(unused_imports)]
        use crate::scope::SharedSymbol;
        #[allow(unused_imports)]
        use crate::scope::Symbol;
        #[allow(unused_imports)]
        use core::cell::RefCell;
        #[allow(unused_imports)]
        use mvutils::enum_val_ref;

        let shared_sym: SharedSymbol = $scope.borrow().get_symbol($sym);
        let data = shared_sym.get();

        match data {
            Symbol::$target($name) => Some($code),
            _ => None,
        }
    }};
    (($scope:ident => $sym:expr) try as mut $target:ident, $name:ident => $code:block) => {{
        #[allow(unused_imports)]
        use crate::scope::ResolvedScope;
        #[allow(unused_imports)]
        use crate::scope::SharedSymbol;
        #[allow(unused_imports)]
        use crate::scope::Symbol;
        #[allow(unused_imports)]
        use core::cell::RefCell;
        #[allow(unused_imports)]
        use mvutils::enum_val_ref_mut;

        let shared_sym: SharedSymbol = $scope.borrow().get_symbol($sym);
        let data = shared_sym.get_mut();
        match data {
            Symbol::$target($name) => Some($code),
            _ => None,
        }
    }};
}

pub trait SwizzlePart {
    fn swizzle_part(&self) -> Option<usize>;
}

impl SwizzlePart for char {
    fn swizzle_part(&self) -> Option<usize> {
        match self {
            'x' | 'r' | 'u' => Some(0),
            'y' | 'g' | 'v' => Some(1),
            'z' | 'b' => Some(2),
            'w' | 'a' => Some(3),
            _ => None,
        }
    }
}
