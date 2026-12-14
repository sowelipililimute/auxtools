use crate::operands::{DMString, GlobalVar, Variable};

#[derive(Debug, PartialEq, Clone)]
pub enum Field {
    Named(String),
    Constant(String),
    Static(GlobalVar),
}

impl Field {
    pub fn var(self) -> Variable {
        match self {
            Field::Named(name) | Field::Constant(name) => {
                Variable::Field(DMString(name.into_bytes()))
            }
            Field::Static(global) => Variable::Global(global),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct ChainBuilder {
    var: Variable,
}

impl ChainBuilder {
    pub fn begin(base: Variable) -> Self {
        let var = match base {
            Variable::Cache => Variable::Null,

            other => Variable::SetCache(Box::new(other), Box::new(Variable::Null)),
        };

        Self { var }
    }

    fn resolve(var: &mut Variable) {
        match var {
            Variable::Null => {
                *var = Variable::Cache;
            }

            Variable::SetCache(lhs, rhs) => match **rhs {
                Variable::SetCache { .. } => {
                    Self::resolve(rhs);
                }
                _ => {
                    *var = (**lhs).clone();
                }
            },

            _ => {}
        }
    }

    fn last_setcache_rhs(var: &mut Variable) -> Option<&mut Box<Variable>> {
        if let Variable::SetCache(_, rhs) = var {
            if let Variable::SetCache { .. } = **rhs {
                return Self::last_setcache_rhs(rhs.as_mut());
            }

            return Some(rhs);
        }

        None
    }

    pub fn append(&mut self, field: Field) {
        if let Some(rhs) = Self::last_setcache_rhs(&mut self.var) {
            **rhs = Variable::SetCache(Box::new(field.var()), Box::new(Variable::Null));
            return;
        }

        assert!(self.var == Variable::Null);
        self.var = Variable::SetCache(Box::new(field.var()), Box::new(Variable::Null));
    }

    pub fn get(mut self) -> Variable {
        Self::resolve(&mut self.var);
        self.var
    }

    pub fn get_field(mut self, field: Field) -> Variable {
        if let Some(rhs) = Self::last_setcache_rhs(&mut self.var) {
            **rhs = field.var();
            return self.var;
        }

        field.var()
    }

    pub fn get_leaf(mut self, leaf: Variable) -> Variable {
        if let Some(rhs) = Self::last_setcache_rhs(&mut self.var) {
            **rhs = leaf;
            return self.var;
        }

        leaf
    }

    pub fn get_initial_field(self, field: Field) -> Variable {
        self.get_leaf(Variable::Initial(Box::new(field.var())))
    }
}
