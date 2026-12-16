//! Lombok's field-name conventions are different from JavaBeans
//! decapitalization, especially for primitive booleans and field prefixes.
use super::{annotation, argument};
use crate::annotations;
use rivo_syntax::{Symbol, Unit};

pub(super) fn title(name: &str) -> String {
    let mut chars = name.chars();
    if let Some(first) = chars.next() {
        format!("{}{}", first.to_uppercase(), chars.as_str())
    } else {
        String::new()
    }
}

pub(super) fn property(name: &str) -> String {
    let mut chars = name.chars();
    if let Some(first) = chars.next() {
        format!("{}{}", first.to_lowercase(), chars.as_str())
    } else {
        String::new()
    }
}

pub(super) struct Names {
    pub base: String,
    pub capitalized: String,
    pub chain: bool,
    pub fluent: bool,
    pub boolean: bool,
}

fn strip(name: &str, prefix: &str) -> Option<String> {
    if prefix.is_empty() {
        return Some(name.to_owned());
    }
    let tail = name.strip_prefix(prefix)?;
    let next = tail.chars().next()?;
    if prefix.ends_with(char::is_alphabetic) && next.is_lowercase() {
        return None;
    }
    Some(property(tail))
}

impl Names {
    pub fn for_field(unit: &Unit, owner: &Symbol, field: &Symbol, name: &str) -> Option<Self> {
        let scopes = [
            annotation(unit, field, "experimental.Accessors"),
            annotation(unit, owner, "experimental.Accessors"),
        ];
        let setting = |key: &str| scopes.iter().flatten().find_map(|a| argument(a, key));
        let fluent = setting("fluent") == Some("true");
        let chain = setting("chain").map_or(fluent, |v| v == "true");
        let prefixes = scopes
            .iter()
            .flatten()
            .find(|a| argument(a, "prefix").is_some());
        let base = if let Some(a) = prefixes {
            let options = annotations::strings(a, &["prefix"]);
            if options.is_empty() && argument(a, "prefix") == Some("{}") {
                name.to_owned()
            } else {
                options.iter().find_map(|p| strip(name, p))?
            }
        } else {
            name.to_owned()
        };
        let boolean = field.ty == "boolean";
        let effective = base
            .strip_prefix("is")
            .filter(|n| boolean && n.starts_with(|c: char| !c.is_lowercase()))
            .unwrap_or(&base);
        let capitalized = title(effective);
        Some(Self {
            base,
            capitalized,
            fluent,
            chain,
            boolean,
        })
    }
    pub fn getter(&self) -> String {
        if self.fluent {
            self.base.clone()
        } else {
            format!(
                "{}{}",
                if self.boolean { "is" } else { "get" },
                self.capitalized
            )
        }
    }
    pub fn setter(&self) -> String {
        if self.fluent {
            self.base.clone()
        } else {
            format!("set{}", self.capitalized)
        }
    }
}
