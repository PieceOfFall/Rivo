use crate::source_signature::matching;
use rivo_java::{ApiMethod, RefId, Resolver};
use rivo_java_se::generics;
use rivo_syntax::{Import, Kind, Unit, UseKind};

pub(super) struct Target {
    pub owner: String,
    pub member: Item,
}

pub(super) enum Item {
    Type,
    Field(String),
    Method(ApiMethod),
}

fn class_name(raw: &str) -> Option<String> {
    let base = raw.split('<').next()?.trim_end_matches("[]");
    if base.is_empty() || base.len() > 2048 {
        return None;
    }
    let fqn = if base.contains('.') {
        base.to_owned()
    } else {
        format!("java.lang.{base}")
    };
    rivo_java_se::is_platform_type(&fqn).then_some(fqn)
}

impl Target {
    pub fn key(&self) -> String {
        match &self.member {
            Item::Type => self.owner.clone(),
            Item::Field(name) => format!("{}#{name}", self.owner),
            Item::Method(api) => format!("{}#{}({})", self.owner, api.name, api.params.join(",")),
        }
    }

    pub fn top_level(&self) -> &str {
        let mut name = self.owner.as_str();
        while let Some((outer, _)) = name.rsplit_once('.') {
            if !rivo_java_se::is_platform_type(outer) {
                break;
            }
            name = outer;
        }
        name
    }

    pub fn import(import: &Import, sdk: Option<u16>) -> Option<Self> {
        if let Some(owner) = class_name(&import.path) {
            return Some(Self {
                owner,
                member: Item::Type,
            });
        }
        if !import.is_static {
            return None;
        }
        let (raw, member) = import.path.rsplit_once('.')?;
        let owner = class_name(raw)?;
        let api = generics::class(&owner, sdk)?;
        let mut methods = api.methods(member).filter(|m| m.is_static);
        let member = if let Some(method) = methods.next() {
            if methods.next().is_some() {
                return None;
            }
            let params = method
                .signature()?
                .inputs
                .iter()
                .map(|p| format!("{}{}", p.name, "[]".repeat(p.dimensions)))
                .collect();
            Item::Method(ApiMethod {
                owner: owner.clone(),
                name: member.to_owned(),
                is_static: method.is_static,
                varargs: method.varargs,
                params,
            })
        } else {
            Item::Field(member.to_owned())
        };
        Some(Self { owner, member })
    }

    pub fn reference(resolver: &mut Resolver<'_>, id: RefId, sdk: Option<u16>) -> Option<Self> {
        let r = resolver.db.reference(id);
        if let Some(api) = resolver.api_method(id, sdk) {
            return Some(Self {
                owner: api.owner.clone(),
                member: Item::Method(api),
            });
        }
        if
        // An unmatched constructor is not a reference to the type alone.
        // Keep it unresolved until an actual declaration has been selected.
        matches!(r.kind, UseKind::Type | UseKind::Value)
            && let Some(ty) = resolver.inferred_type(id)
            && let Some(owner) = class_name(&ty)
            && owner.rsplit('.').next() == Some(r.name.as_str())
        {
            return Some(Self {
                owner,
                member: Item::Type,
            });
        }
        if r.kind == UseKind::Value {
            let owner = class_name(&resolver.receiver_type(id)?)?;
            return Some(Self {
                owner,
                member: Item::Field(r.name.to_string()),
            });
        }
        None
    }

    pub fn local(&self, unit: &Unit) -> Option<u32> {
        let mut items = unit
            .symbols
            .iter()
            .enumerate()
            .filter(|(i, s)| match &self.member {
                Item::Type => s.kind.is_type() && unit.fqn(*i) == self.owner,
                Item::Field(name) => {
                    matches!(s.kind, Kind::Constant | Kind::Field)
                        && s.name == *name
                        && s.owner.is_some_and(|n| unit.fqn(n as usize) == self.owner)
                }
                Item::Method(api) => {
                    ((s.kind == Kind::Constructor && api.name == "<init>")
                        || (s.kind == Kind::Method && s.name == api.name))
                        && s.owner.is_some_and(|n| unit.fqn(n as usize) == self.owner)
                        && s.params.len() == api.params.len()
                        && s.params
                            .iter()
                            .zip(&api.params)
                            .all(|(formal, expected)| matching(unit, &formal.ty, expected))
                }
            });
        let Some((n, _)) = items.next() else {
            // A Java class with no explicit constructors has no constructor
            // node in its source. The SDK still declares its default <init>.
            if let Item::Method(api) = &self.member
                && api.name == "<init>"
                && api.params.is_empty()
            {
                let ty = unit
                    .symbols
                    .iter()
                    .enumerate()
                    .find(|(i, s)| s.kind == Kind::Class && unit.fqn(*i) == self.owner)?
                    .0 as u32;
                if !unit
                    .symbols
                    .iter()
                    .any(|s| s.owner == Some(ty) && s.kind == Kind::Constructor)
                {
                    return Some(ty);
                }
            }
            return None;
        };
        items.next().is_none().then_some(n as u32)
    }
}
