use std::{cell::RefCell, collections::HashMap, rc::Rc};

use enum_dispatch::enum_dispatch;
use mvutils::unsafe_utils::DangerousCell;

use crate::{iast::ast::{expr::IExpr, ty::IType}, parser::{ast::UniformType, mods::ResMods}, scope::{COUNTER_ID, FnParamFlavour, SymbolId}};
use crate::iast::ast::stmt::IStmt;
use crate::scope::Accesses;

// max's idea for the name here
pub type Symsym = Rc<DangerousCell<Sym>>;
pub type SymbolTable = Rc<RefCell<HashMap<SymbolId, Symsym>>>;

// this is my idea tho :angry:
pub struct Symtab {
    pub symbols: SymbolTable
}

impl Symtab {
    pub fn new() -> Self {
        Self {
            symbols: Rc::new(HashMap::new().into())
        }
    }
    
    pub fn sym(&self) -> SymbolId {
        mvutils::utils::next_id(COUNTER_ID)
    }
    
    pub fn insert_sym(&mut self, id: SymbolId, symbol: Symsym) {
        let mut guard = self.symbols.borrow_mut();
        guard.insert(id, symbol);
    }
    
    pub fn get_symbol(&self, id: SymbolId) -> Symsym {
        let guard = self.symbols.borrow();
        guard.get(&id).expect("critical IBug tm!").clone()
    }
    
    pub fn get_symbol_safe(&self, id: SymbolId) -> Option<Symsym> {
        let guard = self.symbols.borrow();
        guard.get(&id).cloned()
    }
}

#[enum_dispatch]
pub enum Sym {
    Variable(SymVar),
    Function(SymFn),
    FnParam(SymFnParam),
    Struct(SymStruct),
    Field(SymField),
    Uniform(SymUniform),
    PushConstant(SymVar),
    Input(SymVar),
    Output(SymVar),
    Provide(SymVar),
}

pub struct SymVar {
    pub id: SymbolId,
    pub ty: IType,
    pub mods: ResMods,
    pub cnst: bool,
    pub init: Option<IExpr>,
}

pub struct SymFn {
    pub id: SymbolId,
    pub params: Vec<SymbolId>,
    pub return_type: IType,
    pub block: Vec<IStmt>,
    pub accesses: Accesses,
}

pub struct SymField {
    pub id: SymbolId,
    pub ty: IType,
}

pub struct SymFnParam {
    pub id: SymbolId,
    pub ty: IType,
    pub flavour: FnParamFlavour
}

pub struct SymStruct {
    pub id: SymbolId,
    pub fields: Vec<SymbolId>
}

pub struct SymUniform {
    pub id: SymbolId,
    pub ty: IType,
    
    pub set: u32,
    pub binding: u32,
    
    pub mods: ResMods,
    pub uniform_type: UniformType
}

#[macro_export]
macro_rules! rc_danger_gasp_alarm {
    ($expr:expr) => {
        std::rc::Rc::new(mvutils::unsafe_utils::DangerousCell::new($expr))
    }
}