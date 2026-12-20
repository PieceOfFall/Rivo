//! The Java branch of generateSnippetBody iterates Java identifiers.
//! Keep declarations in the example as local text and link only external
//! members. Link labels use the exact spelling of the original identifier.
use super::Doc;
use crate::{ApiMethod, RefId, Resolver, SymbolId, documentation::type_link};
use anyhow::{Result, ensure};
use rivo_java_se::generics;
use rivo_syntax::{Expr, Kind, UseKind};
use std::{collections::BTreeMap, ops::Range};

fn source_target(d: &Doc<'_>, id: SymbolId) -> Option<String> {
    let symbol = d.db.symbol(id);
    if symbol.kind.is_type() {
        return Some(d.db.fqn(id));
    }
    let class = d.db.fqn(d.db.owner_type(id)?);
    match symbol.kind {
        Kind::Method => Some(d.method_target(id, &class)),
        Kind::Constructor => Some(class),
        Kind::Field | Kind::Constant => Some(format!("{class}#{}", symbol.name)),
        _ => None,
    }
}

/// api_method selects the generic declaration, whereas the final link
/// uses its erased JVM parameters (including an unchanged ellipsis).
fn api_target(d: &Doc<'_>, api: ApiMethod) -> Result<Option<String>> {
    let Some(class) = d.library.declaration(&api.owner)? else {
        return Ok(None);
    };
    for method in &class.methods {
        if method.name != api.name
            || api.params.len() != method.parameters.len()
            || (method.flags & 0x0008 != 0) != api.is_static
        {
            continue;
        }
        let matches =
            if let Some(sig) = method.signature.as_deref().and_then(generics::parse_method) {
                sig.inputs
                    .iter()
                    .map(|ty| format!("{}{}", ty.name, "[]".repeat(ty.dimensions)))
                    .eq(api.params.iter().cloned())
            } else {
                method.parameters == api.params
            };
        if matches {
            return Ok(Some(method.target(&api.owner)));
        }
    }
    Ok(None)
}

pub(super) fn links(
    d: &Doc<'_>,
    text: &str,
    external: bool,
) -> Result<BTreeMap<usize, (usize, String)>> {
    let mut result = BTreeMap::new();
    let Some((view, file, offsets)) =
        d.resolver
            .snippet_view(d.id.file, Some(d.id.local), text, external, d.budget)?
    else {
        return Ok(result);
    };
    let mut resolver = Resolver::new(&view);
    let unit = view.unit(file);
    let mut bytes = 0usize;
    let mut add = |range: Range<usize>, target: String| -> Result<()> {
        let Some(label) = text.get(range.clone()) else {
            return Ok(());
        };
        let rendered = type_link(label, &target);
        bytes = bytes.saturating_add(rendered.len());
        ensure!(bytes <= 1_048_576, "Snippet links exceed 1 MiB");
        result.insert(range.start, (range.end, rendered));
        Ok(())
    };
    for import in unit.imports.iter().skip(offsets.inherited_imports) {
        if let Some(range) = offsets.original(import.at.range())
            && let Some(label) = text.get(range.clone())
            && let Some(simple) = label.rsplit('.').next()
            && let Some(target) = d.target(d.id, &import.path)
        {
            add(range.end - simple.len()..range.end, target)?;
        }
    }
    for (index, r) in unit.refs.iter().enumerate() {
        if index % 32 == 0 {
            d.budget.check()?;
        }
        let Some(range) = offsets.original(r.at.range()) else {
            continue;
        };
        let site = RefId {
            file,
            local: index as u32,
        };
        let target = if let Some(id) = resolver.snippet_definition(site) {
            if id.file == file || id.file as usize >= d.db.files.len() {
                continue;
            }
            source_target(d, id)
        } else {
            match r.kind {
                UseKind::Type | UseKind::New => {
                    let name = match &r.receiver {
                        Expr::Typed(name) => name.as_str(),
                        _ => r.name.as_str(),
                    };
                    d.library.qualify(unit, name)
                }
                UseKind::Value if r.receiver == Expr::Unqualified => {
                    d.library.qualify(unit, &r.name)
                }
                UseKind::Value => resolver
                    .api_field(site, None)
                    .map(|(owner, _)| format!("{owner}#{}", r.name)),
                UseKind::Call | UseKind::MethodRef => {
                    if let Some(api) = resolver.api_method(site, None) {
                        api_target(d, api)?
                    } else {
                        None
                    }
                }
                _ => None,
            }
        };
        if let Some(target) = target {
            add(range, target)?;
        }
    }
    Ok(result)
}
