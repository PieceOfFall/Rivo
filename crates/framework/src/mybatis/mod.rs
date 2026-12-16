//! MyBatis mappings are parsed as XML. DTDs are never loaded and SQL text
//! and comments are opaque to symbol renames.
mod parse;
mod sql;

use serde::Serialize;
use std::{collections::BTreeMap, ops::Range};

#[derive(Debug, Clone, Serialize)]
pub struct XmlValue {
    pub text: String,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub enum BindingKind {
    Statement,
    NestedSelect,
    ResultType,
    ParameterType,
    Property,
    MapperClass,
}

#[derive(Clone, Debug, Serialize)]
pub struct Binding {
    pub value: XmlValue,
    pub kind: BindingKind,
    pub owner: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Statement {
    pub id: String,
    pub operation: String,
    pub content: Range<usize>,
    pub result_map: Option<String>,
    pub result_type: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Mapper {
    pub namespace: XmlValue,
    pub statements: Vec<Statement>,
    pub bindings: Vec<Binding>,
    fragments: BTreeMap<String, Range<usize>>,
}

impl Mapper {
    pub fn method_links<'a>(
        &'a self,
        owner: &'a str,
        name: &'a str,
    ) -> impl Iterator<Item = &'a Binding> {
        self.bindings.iter().filter(move |b| {
            if !matches!(b.kind, BindingKind::Statement | BindingKind::NestedSelect) {
                return false;
            }
            let (class, method) = b
                .value
                .text
                .rsplit_once('.')
                .unwrap_or((&self.namespace.text, &b.value.text));
            class == owner && name == method
        })
    }
}
