//! SDK declaration lookup. Read only the declaring source, identified by
//! the release-specific overload table. A source attachment cannot add an
//! overload to the platform visible to a Java 8 project.
mod availability;
pub(crate) use availability::visible;
mod comment;
mod contracts;
mod header;
mod links;
mod parents;
mod target;
mod types;

struct Doc<'a> {
    sdk: &'a crate::sdk_sources::Sources,
    file: &'a Document,
    target: &'a Target,
    local: u32,
    owner: u32,
    key: String,
    release: Option<u16>,
    budget: &'a Budget,
}

impl Doc<'_> {
    fn symbol(&self) -> &rivo_syntax::Symbol {
        &self.file.unit.symbols[self.local as usize]
    }
    fn class(&self) -> &rivo_syntax::Symbol {
        &self.file.unit.symbols[self.owner as usize]
    }
    fn implicit(&self) -> bool {
        self.local == self.owner && matches!(self.target.member, target::Item::Method(_))
    }
    fn render(&self) -> Result<String> {
        self.budget.check()?;
        let mut text = self.header();
        if !self.implicit() {
            text += &self.comment()?;
        }
        anyhow::ensure!(text.len() <= 1 << 20, "SDK documentation exceeds 1 MiB");
        Ok(text)
    }
}

use self::target::Target;
use crate::{Libraries, sdk_sources::Document};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{RefId, Resolver, Snapshot, Source, SymbolId};
use rivo_syntax::{Expr, Kind, Span};
use serde_json::Value;
use std::sync::Arc;

impl Document {
    fn source(&self, p: &Project) -> Source {
        Source {
            path: self.path(p),
            unit: self.unit.clone(),
            bytes: self.text.len() as u64,
        }
    }

    fn report(
        &self,
        p: &Project,
        sdk: &crate::sdk_sources::Sources,
        target: &Target,
        release: Option<u16>,
        budget: &Budget,
    ) -> Result<Option<Value>> {
        let Some(local) = target.local(&self.unit) else {
            return Ok(None);
        };
        if !visible(&self.unit, local, release, budget)? {
            return Ok(None);
        }
        let id = SymbolId { file: 0, local };
        let db = Snapshot::for_navigation(vec![self.source(p)], budget)?;
        let mut report = db.symbol_info_from(&self.text, id.into(), 1)?;
        if db.symbol(id).kind == Kind::Constructor
            && let Some(ty) = db.owner_type(id)
        {
            report["symbolInfo"] =
                db.symbol_info_from(&self.text, ty.into(), 1)?["symbolInfo"].take();
        }
        let owner = if db.symbol(id).kind.is_type() {
            local
        } else {
            db.symbol(id).owner.unwrap_or(local)
        };
        let doc = Doc {
            sdk,
            file: self,
            target,
            local,
            owner,
            key: target.key(),
            release,
            budget,
        };
        report["documentation"] = doc.render()?.into();
        Ok(Some(report))
    }
}

impl Libraries {
    fn sdk_source(
        &self,
        target: &Target,
        release: Option<u16>,
        budget: &Budget,
    ) -> Result<Option<Arc<Document>>> {
        // Target::reference can select a public method on a package-private
        // ancestor. This does not make that ancestor an importable type.
        if !rivo_java_se::is_platform_type(&target.owner)
            && !(matches!(target.member, target::Item::Method(_))
                && rivo_java_se::generics::class_for_inheritance(&target.owner, release).is_some())
        {
            return Ok(None);
        }
        self.sdk.read(target.top_level(), budget)
    }

    pub fn sdk_info(
        &self,
        p: &Project,
        db: &Snapshot,
        path: &str,
        position: (usize, usize),
        budget: &Budget,
    ) -> Result<Option<Value>> {
        let Ok(file) = db.file(path) else {
            return Ok(None);
        };
        let unit = db.unit(file);
        let hit = |span: &Span, name: &str| {
            span.line as usize == position.0
                && (span.column as usize..span.column as usize + name.encode_utf16().count())
                    .contains(&position.1)
        };
        let sdk = db
            .release(file)
            .or_else(|| crate::java_home().and_then(|p| rivo_toolchain::jdk::major(&p)));
        let target = if let Some((n, r)) = unit
            .refs
            .iter()
            .enumerate()
            .find(|(_, r)| hit(&r.at, &r.name))
        {
            let id = RefId {
                file,
                local: n as u32,
            };
            let mut resolver = Resolver::new(db);
            let mut selected = Target::reference(&mut resolver, id, sdk);
            // A field of another SDK class can supply the receiver. Resolve
            // it in its own import context before binding the next call.
            if selected.is_none()
                && let Expr::Ref(offset) = r.receiver
                && let Some(at) = db.reference_at(file, offset)
                && let Some(prev) = Target::reference(&mut resolver, at, sdk)
                && let Some(doc) = self.sdk_source(&prev, sdk, budget)?
            {
                let overlay = db.with_declarations(vec![doc.source(p)], budget)?;
                selected = Target::reference(&mut Resolver::new(&overlay), id, sdk);
            }
            selected
        } else {
            unit.imports
                .iter()
                .find(|i| hit(&i.at, &i.path))
                .and_then(|i| Target::import(i, sdk))
        };
        let Some(target) = target else {
            return Ok(None);
        };
        let Some(doc) = self.sdk_source(&target, sdk, budget)? else {
            return Ok(None);
        };
        doc.report(p, &self.sdk, &target, sdk, budget)
    }
}
