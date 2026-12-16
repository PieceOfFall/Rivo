//! Source-only projections of Lombok's field-backed methods. These are
//! navigation edges to real symbols, never editable synthetic source files.
mod builder;
mod inspect;
mod naming;
use super::{Snapshot, SymbolId, annotations};
pub use builder::Builder;
use naming::Names;
use rivo_syntax::{Annotation, Kind, Lang, Symbol, Unit};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Getter,
    Setter,
    Wither,
    BuilderSetter,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub name: String,
    pub role: Role,
    pub chain: bool,
}

impl Member {
    pub fn arity(&self) -> usize {
        usize::from(self.role != Role::Getter)
    }
}

fn annotation<'a>(unit: &Unit, s: &'a Symbol, name: &str) -> Option<&'a Annotation> {
    if s.annotations.is_empty() {
        return None;
    }
    let simple = annotations::short(name);
    let attr = s.annotated(simple)?;
    let target = format!("lombok.{name}");
    let path = annotations::imported(unit, &attr.name);
    if path == target {
        return Some(attr);
    }
    if path.contains('.') || path != simple {
        return None;
    }
    let (package, _) = target.rsplit_once('.')?;
    if unit
        .imports
        .iter()
        .any(|imp| !imp.is_static && imp.path.strip_suffix(".*") == Some(package))
        && !unit
            .symbols
            .iter()
            .any(|s| s.kind.is_type() && s.name == simple)
    {
        return Some(attr);
    }
    None
}

fn argument<'a>(a: &'a Annotation, key: &str) -> Option<&'a str> {
    annotations::arguments(a).find_map(|(k, v)| (k == key).then_some(v))
}

fn enabled(unit: &Unit, owner: &Symbol, field: &Symbol, name: &str, implied: bool) -> bool {
    let direct = annotation(unit, field, name);
    if field.has_flag("static") && direct.is_none() {
        return false;
    }
    direct
        .or_else(|| annotation(unit, owner, name))
        .map_or(implied, |a| {
            argument(a, "value").is_none_or(|v| annotations::short(v) != "NONE")
        })
}

impl Snapshot {
    pub fn lombok_members(&self, id: SymbolId) -> Vec<Member> {
        self.lombok_members_named(id, &self.symbol(id).name)
    }
    /// Project the same roles for a proposed name, accounting for existing
    /// source methods. Renames can compare the two sets before writing.
    pub fn lombok_members_named(&self, id: SymbolId, name: &str) -> Vec<Member> {
        let unit = self.unit(id.file);
        let field = self.symbol(id);
        if unit.lang != Lang::Java || field.kind != Kind::Field || name.starts_with('$') {
            return vec![];
        }
        let Some(class) = self.owner_type(id) else {
            return vec![];
        };
        let owner = self.symbol(class);
        if field.annotations.is_empty() && owner.annotations.is_empty() {
            return vec![];
        }
        let mut out = Vec::new();
        let value = annotation(unit, owner, "Value").is_some();
        let data = annotation(unit, owner, "Data").is_some();
        let immutable = field.has_flag("final")
            || (value && annotation(unit, field, "experimental.NonFinal").is_none());
        if let Some(names) = Names::for_field(unit, owner, field, name) {
            let mut add = |role: Role, name: String, chain: bool| {
                let method = Member { name, role, chain };
                if !unit.symbols.iter().any(|s| {
                    s.kind == Kind::Method
                        && s.owner == field.owner
                        && s.name.eq_ignore_ascii_case(&method.name)
                        && s.params.len() == method.arity()
                        && annotation(unit, s, "experimental.Tolerate").is_none()
                }) {
                    out.push(method);
                }
            };
            if enabled(unit, owner, field, "Getter", data || value) {
                add(Role::Getter, names.getter(), false);
            }
            if !immutable && enabled(unit, owner, field, "Setter", data) {
                add(
                    Role::Setter,
                    names.setter(),
                    names.chain && !field.has_flag("static"),
                );
            }
            if !field.has_flag("static") && enabled(unit, owner, field, "With", false) {
                add(Role::Wither, format!("with{}", names.capitalized), true);
            }
        }
        if !field.has_flag("static")
            && annotation(unit, field, "Singular").is_none()
            && let Some(builder) = self.lombok_builder(class)
        {
            out.push(Member {
                role: Role::BuilderSetter,
                name: builder.setter(name),
                chain: true,
            });
        }
        out
    }
}
