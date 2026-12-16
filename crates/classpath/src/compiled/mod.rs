//! Java library navigation without a decompiler process. Resolve overloads
//! against the calling source set, then project just the selected class into
//! IDEA's declaration and quick documentation formats.
mod annotations;
mod attachment;
mod documentation;
mod inference;
mod inheritance;
mod layout;
mod type_use;
mod types;

use crate::{
    Libraries,
    checks::index::Index,
    classfile::{self, annotations::presentation::Attributes, view},
    declarations::{
        self,
        binary::{self, BinaryMember},
    },
};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, Snapshot};
use rivo_java_se::generics;
use rivo_syntax::Kind;
use serde_json::Value;
use std::sync::Arc;

struct Class {
    package: String,
    name: String,
    flags: usize,
    parameters: Vec<String>,
    bounds: Vec<(String, String)>,
    parents: Vec<String>,
}

impl Class {
    fn from(header: &classfile::Header<'_>, flags: usize) -> Self {
        let (package, name) = header.name.rsplit_once('/').unwrap_or(("", header.name));
        let mut parameters = vec![];
        let mut bounds = vec![];
        let mut parents = Vec::new();
        if let Some(generic) = header.signature.and_then(generics::parse_class) {
            for param in generic.parameters {
                for bound in param.bounds {
                    bounds.push((param.name.clone(), bound.to_string()));
                }
                parameters.push(param.name);
            }
            parents = generic.parents.iter().map(ToString::to_string).collect();
        }
        if parents.is_empty() {
            parents = header
                .parents
                .iter()
                .map(|p| p.replace(['/', '$'], "."))
                .collect();
        }
        Self {
            package: package.replace('/', "."),
            name: name.replace('$', "."),
            flags,
            parameters,
            bounds,
            parents,
        }
    }

    fn interface(&self) -> bool {
        self.flags & 0x200 != 0
    }

    fn simple(&self) -> &str {
        self.name.rsplit('.').next().unwrap_or(&self.name)
    }

    fn full_name(&self) -> String {
        if self.package.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.package, self.name)
        }
    }
}

struct Member<'a> {
    decl: BinaryMember,
    attrs: Attributes<'a>,
    constant: Option<String>,
    flags: usize,
    code: Option<&'a [u8]>,
    local: Option<u32>,
}

impl Member<'_> {
    fn constructor(&self) -> bool {
        self.decl.symbol.kind == Kind::Constructor
    }
    fn field(&self) -> bool {
        self.decl.symbol.kind == Kind::Field
    }
}

struct Parsed<'a> {
    class: Class,
    attrs: Attributes<'a>,
    members: Vec<Member<'a>>,
    details: view::Details<'a>,
}

impl<'a> Parsed<'a> {
    fn read(name: &str, bytes: &'a [u8], flags: Option<usize>, budget: &Budget) -> Result<Self> {
        let (header, fields, details) = view::parse(bytes)?;
        ensure!(header.name == name, "Class and archive entry disagree");
        let class = Class::from(&header, flags.unwrap_or(header.flags));
        let mut members = Vec::new();
        let mut local = 0;
        let mut expanded = 0;
        let attrs = details.presentation(None, Kind::Class, 0, &mut expanded)?;
        for (n, (item, info)) in fields.iter().zip(&details.members).enumerate() {
            if n % 64 == 0 {
                budget.check()?;
            }
            expanded += item.name.len()
                + item.descriptor.len()
                + item.signature.map_or(0, str::len)
                + item.exceptions.iter().map(|x| x.len()).sum::<usize>();
            ensure!(expanded <= 1_048_576, "Class signature table is too large");
            let Some(mut decl) = binary::member(item, class.simple()) else {
                continue;
            };
            let pos = (item.flags & 2 == 0).then(|| {
                local += 1;
                local
            });
            classfile::names::assign(&mut decl.symbol, info);
            let attrs = details.presentation(
                Some(n),
                decl.symbol.kind,
                decl.symbol.params.len(),
                &mut expanded,
            )?;
            let constant = info
                .constant
                .and_then(|i| details.field_value(i, item.descriptor));
            expanded += constant.as_ref().map_or(0, String::len);
            ensure!(
                expanded <= 1_048_576,
                "Class declaration view exceeds 1 MiB"
            );
            members.push(Member {
                attrs,
                constant,
                decl,
                flags: item.flags,
                code: info.linear_code(),
                local: pos,
            });
        }
        Ok(Self {
            class,
            attrs,
            members,
            details,
        })
    }
}

/// A known owner with an unresolved member is authoritative. It must not
/// fall through to a catalog containing other modules or a different JAR.
pub enum CompiledInfo {
    Found(Value),
    Unresolved(anyhow::Error),
    NoTarget,
}

fn static_owner(db: &Snapshot, file: u32, position: (usize, usize), first_library: usize) -> bool {
    db.unit(file).imports.iter().any(|import| {
        import.is_static
            && import.at.line as usize == position.0
            && (import.at.column as usize
                ..import.at.column as usize + import.path.encode_utf16().count())
                .contains(&position.1)
            && import.path.rsplit_once('.').is_some_and(|(owner, _)| {
                db.types_named(owner)
                    .iter()
                    .any(|id| id.file as usize >= first_library)
            })
    })
}

impl Libraries {
    /// A read-only dependency overlay must not change a project query or
    /// inject synthetic sources into the persistent navigation index.
    pub fn compiled_info(
        &self,
        project: &Project,
        db: &Arc<Snapshot>,
        path: &str,
        position: (usize, usize),
        budget: &Budget,
    ) -> Result<CompiledInfo> {
        let Ok(file) = db.file(path) else {
            return Ok(CompiledInfo::NoTarget);
        };
        let mut cp = self.check_classpath(project, budget)?;
        let data = cp.for_file(project, db, file, budget)?;
        let Some(index) = cp.active() else {
            return Ok(CompiledInfo::NoTarget);
        };
        if data.files.len() == db.files.len() {
            return Ok(CompiledInfo::NoTarget);
        }
        let target = match Resolver::new(&data).at(path, position.0, position.1) {
            Ok(d) => d,
            Err(error) if static_owner(&data, file, position, db.files.len()) => {
                return Ok(CompiledInfo::Unresolved(error));
            }
            Err(_) => return Ok(CompiledInfo::NoTarget),
        };
        let id = target.symbol;
        if (id.file as usize) < db.files.len() || target.parameter.is_some() {
            return Ok(CompiledInfo::NoTarget);
        }
        let owner = data.unit(id.file).fqn(0);
        let Some(loc) = index.locate(&owner) else {
            return Ok(CompiledInfo::NoTarget);
        };
        let root = &index.archives.roots[loc.root];
        let sources = cp.attachments(project, root, budget)?;
        if let Some(report) = attachment::find(index, &loc, sources, &data, id, project, budget)? {
            return Ok(CompiledInfo::Found(report));
        }
        let Some(internal) = loc.entry.strip_suffix(".class") else {
            return Ok(CompiledInfo::NoTarget);
        };
        Ok(layout::report(index, internal, id.local, project, budget)?
            .map_or(CompiledInfo::NoTarget, CompiledInfo::Found))
    }
}
