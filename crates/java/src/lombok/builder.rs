use super::{annotation, argument, naming};
use crate::{Snapshot, SymbolId, annotations};
use rivo_syntax::{Kind, Lang};

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Builder {
    pub class_name: String,
    pub factory: String,
    pub build: String,
    pub to_builder: bool,
    pub setter_prefix: String,
}
impl Builder {
    pub(super) fn setter(&self, name: &str) -> String {
        if self.setter_prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{}{}", self.setter_prefix, naming::title(name))
        }
    }
}
impl Snapshot {
    pub fn lombok_builder(&self, id: SymbolId) -> Option<Builder> {
        let unit = self.unit(id.file);
        let s = self.symbol(id);
        if unit.lang != Lang::Java || !matches!(s.kind, Kind::Class | Kind::Record) {
            return None;
        }
        let a = annotation(unit, s, "Builder")?;
        let string = |key: &str, default: &str| {
            argument(a, key)
                .and_then(annotations::literal)
                .map_or_else(|| default.to_owned(), |s| s.into_owned())
        };
        let class = string("builderClassName", "");
        let class = if class.is_empty() {
            format!("{}Builder", s.name)
        } else {
            class
        };
        let class_name = format!("{}.{class}", self.fqn(id));
        if !self.types_named(&class_name).is_empty() {
            return None;
        }
        Some(Builder {
            class_name,
            factory: string("builderMethodName", "builder"),
            build: string("buildMethodName", "build"),
            to_builder: argument(a, "toBuilder") == Some("true"),
            setter_prefix: string("setterPrefix", ""),
        })
    }
}
