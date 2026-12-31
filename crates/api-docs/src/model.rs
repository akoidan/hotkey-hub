/// Everything the documentation says, independent of how it's written.
pub struct Docs {
    pub intro: Vec<String>,
    pub sections: Vec<Section>,
}

pub struct Section {
    pub title: String,
    pub text: Vec<String>,
    pub items: Vec<Item>,
}

pub enum Item {
    /// Another name for a type, or a list of allowed values.
    Alias {
        name: String,
        text: Vec<String>,
        types: Vec<String>,
    },
    Class {
        name: String,
        text: Vec<String>,
        fields: Vec<Variable>,
    },
    Function {
        name: String,
        text: Vec<String>,
        arguments: Vec<Variable>,
        returns: Option<Variable>,
    },
    Value {
        name: String,
        text: Vec<String>,
        kind: String,
    },
}

/// An argument, a field or a result.
pub struct Variable {
    pub name: String,
    pub optional: bool,
    pub kind: String,
    pub text: String,
}

impl Variable {
    /// `opts?`
    pub fn marked_name(&self) -> String {
        format!("{}{}", self.name, if self.optional { "?" } else { "" })
    }
}

pub fn argument_names(arguments: &[Variable]) -> String {
    arguments.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
}
