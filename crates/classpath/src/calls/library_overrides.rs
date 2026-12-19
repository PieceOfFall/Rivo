//! Bounded outgoing override search over non-SDK library JARs using the
//! cached per-archive member tables. Mirrors IDEA's `OverridingMethodsSearch`
//! inside `CalleeMethodsTreeStructure` for Maven/Gradle dependency classes.
use crate::{archive::Location, catalog::Catalog, classfile, declarations::relative, roots::Kind};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{ExternalCall, Resolver, Snapshot, SymbolId, display_call_parameters};
use rivo_java_se::descriptor;
use std::collections::{BTreeMap, HashMap, HashSet};

// Bit 31 is reserved by `platform::attached::scope::SOURCE`, bit 30 by `attached::fields::FIRST`.
pub(super) const LIB_KEY_BIT: u32 = 1 << 29;
const MAX_EXPANDED_BYTES: usize = 32 << 20;
const MAX_RESULTS: usize = 65_536;
const MAX_SUPERTYPES: usize = 512;

#[derive(Clone)]
pub(super) struct LibMethod {
    pub binding: Option<SymbolId>,
    pub owner_jvm: String,
    pub name: String,
    pub erased_params: Vec<String>,
    pub type_param_slots: Vec<bool>,
}

pub(super) fn target_from_symbol(
    db: &Snapshot,
    catalog: &Catalog,
    id: SymbolId,
) -> Option<LibMethod> {
    let method = db.symbol(id);
    let owner = db.owner_type(id)?;
    let owner_sym = db.symbol(owner);
    let owner_fqn = db.fqn(owner);
    let owner_jvm = catalog
        .get(&owner_fqn)
        .and_then(|loc| catalog.indexed_binary(&owner_fqn, loc))
        .as_ref()
        .and_then(|loc| {
            let entry = loc.entry.strip_suffix(".class")?;
            let stripped = entry.strip_prefix("classes/").unwrap_or(entry);
            Some(stripped.to_owned())
        })
        .unwrap_or_else(|| owner_fqn.replace('.', "/"));
    let r = Resolver::new(db);
    let erased = r.erased_parameters(id);
    let mut type_params: HashSet<&str> = owner_sym.type_params.iter().map(String::as_str).collect();
    type_params.extend(method.type_params.iter().map(String::as_str));
    let type_param_slots = method
        .params
        .iter()
        .map(|p| {
            let base =
                p.ty.trim()
                    .trim_end_matches("...")
                    .trim_end_matches("[]")
                    .trim();
            type_params.contains(base)
        })
        .collect();
    Some(LibMethod {
        binding: Some(id),
        owner_jvm,
        name: method.name.clone(),
        erased_params: erased,
        type_param_slots,
    })
}

pub(super) fn search(
    catalog: &Catalog,
    project: &Project,
    db: &Snapshot,
    target: &LibMethod,
    store: &mut Vec<LibMethod>,
    budget: &Budget,
) -> Result<Vec<ExternalCall>> {
    let lower = target.name.to_ascii_lowercase();
    let is_object = target.owner_jvm == "java/lang/Object";
    let mut subtype_cache: HashMap<String, bool> = HashMap::new();
    subtype_cache.insert(target.owner_jvm.clone(), true);
    if !is_object {
        subtype_cache.insert("java/lang/Object".into(), false);
    }

    let mut found: BTreeMap<String, (String, LibMethod)> = BTreeMap::new();
    let mut expanded = 0usize;

    for (root_id, root) in catalog.archives.roots.iter().enumerate() {
        budget.check()?;
        if root.sdk()
            || matches!(root.kind, Kind::SdkSources)
            || root
                .path
                .file_name()
                .is_some_and(|s| s.to_string_lossy().ends_with("-sources.jar"))
        {
            continue;
        }
        let Ok(table) = catalog.members.get(root_id, root, None, budget) else {
            continue;
        };
        let mut entries: Vec<String> = Vec::new();
        table.search(&lower, budget, |entry, members| {
            if entry.ends_with(".class")
                && !is_numbered_class(entry)
                && members.split('\t').any(|m| m == target.name)
            {
                entries.push(entry.to_owned());
            }
        })?;
        for entry in entries {
            budget.check()?;
            if found.len() >= MAX_RESULTS || expanded >= MAX_EXPANDED_BYTES {
                break;
            }
            let loc = Location {
                root: root_id,
                entry: entry.clone(),
            };
            let Some(bytes) = catalog.archives.optional(&loc, budget)? else {
                continue;
            };
            expanded += bytes.len();
            let mut matched_desc: Option<(String, Vec<String>)> = None;
            let Ok(header) = classfile::declarations(&bytes, |item| {
                if matched_desc.is_some()
                    || item.name != target.name
                    || item.flags & (0x0002 | 0x0008 | 0x0040 | 0x1000) != 0
                {
                    return;
                }
                if let Some(params) = decode_erased_params(item.descriptor, item.varargs)
                    && params_match(target, &params)
                {
                    matched_desc = Some((item.descriptor.to_owned(), params));
                }
            }) else {
                continue;
            };
            let Some((descriptor, cand_params)) = matched_desc else {
                continue;
            };
            if header.name == target.owner_jvm {
                continue;
            }
            if is_object {
                if header.flags & 0x0200 != 0 {
                    continue;
                }
            } else if !is_subtype(
                catalog,
                &header.parents,
                &target.owner_jvm,
                &mut subtype_cache,
                &mut expanded,
                budget,
            )? {
                subtype_cache.insert(header.name.to_owned(), false);
                continue;
            }
            subtype_cache.insert(header.name.to_owned(), true);

            let owner_display = header.name.replace(['/', '$'], ".");
            let params_display = display_call_parameters(
                cand_params.iter().map(|t| rivo_java::display_call_type(t)),
                false,
            );
            let signature = format!("{owner_display}.{}({params_display})", target.name);
            let mirror = crate::source_signature::Mirror::lookup(
                project,
                catalog,
                header.source_class().as_deref(),
                Some(header.version),
                &owner_display,
                budget,
            )?;
            // Resolving the project's parent classes may have loaded this
            // declaration already. Bind by binary location and descriptor
            // before mapping the node to its optional source attachment.
            let binary_path = format!("{}!/{entry}", relative(project.root(), &root.path));
            let binding = db.file(&binary_path).ok().and_then(|file| {
                let unit = db.unit(file);
                unit.binary_methods.iter().find_map(|m| {
                    (m.descriptor.as_ref() == descriptor
                        && unit.symbols[m.local as usize].name == target.name)
                        .then_some(SymbolId {
                            file,
                            local: m.local,
                        })
                })
            });
            let file_path = match mirror {
                Some(mirror) => {
                    expanded += mirror.file.bytes as usize;
                    mirror
                        .method(
                            catalog,
                            &target.name,
                            rivo_syntax::Kind::Method,
                            &descriptor,
                        )
                        .map(|_| mirror.file.path)
                }
                None => None,
            }
            .unwrap_or(binary_path);
            let next_target = LibMethod {
                binding,
                owner_jvm: header.name.to_owned(),
                name: target.name.clone(),
                erased_params: cand_params,
                type_param_slots: vec![false; target.erased_params.len()],
            };
            found.entry(signature).or_insert((file_path, next_target));
        }
        if found.len() >= MAX_RESULTS || expanded >= MAX_EXPANDED_BYTES {
            break;
        }
    }

    let mut out = Vec::with_capacity(found.len());
    for (signature, (file_path, next_target)) in found {
        let idx = store.len() as u32;
        ensure!(idx < LIB_KEY_BIT, "Library call key space exhausted");
        store.push(next_target);
        out.push(ExternalCall {
            key: LIB_KEY_BIT | idx,
            signature,
            file_path,
            usages: 1,
        });
    }
    Ok(out)
}

fn is_numbered_class(entry: &str) -> bool {
    let stem = entry.strip_suffix(".class").unwrap_or(entry);
    let base = stem.rsplit('/').next().unwrap_or(stem);
    base.split('$')
        .skip(1)
        .any(|part| part.bytes().next().is_some_and(|b| b.is_ascii_digit()))
}

fn decode_erased_params(desc: &str, varargs: bool) -> Option<Vec<String>> {
    let mut raw = descriptor::parameters(desc)?;
    let mut out = Vec::new();
    while !raw.is_empty() {
        let mut ty = descriptor::decode(descriptor::take_type(&mut raw)?)?;
        if varargs
            && raw.is_empty()
            && let Some(stem) = ty.strip_suffix("[]")
        {
            ty = format!("{stem}...");
        }
        out.push(ty);
    }
    Some(out)
}

fn params_match(target: &LibMethod, cand: &[String]) -> bool {
    if cand.len() != target.erased_params.len() {
        return false;
    }
    for (idx, (c, t)) in cand.iter().zip(&target.erased_params).enumerate() {
        if target.type_param_slots.get(idx).copied().unwrap_or(false) {
            continue;
        }
        let c_norm = c.trim_end_matches("...").trim_end_matches("[]");
        let t_norm = t.trim_end_matches("...").trim_end_matches("[]");
        let c_arr = c.matches("[]").count() + usize::from(c.ends_with("..."));
        let t_arr = t.matches("[]").count() + usize::from(t.ends_with("..."));
        if c_arr != t_arr {
            return false;
        }
        let c_simple = c_norm.rsplit('.').next().unwrap_or(c_norm);
        let t_simple = t_norm.rsplit('.').next().unwrap_or(t_norm);
        if c_norm != t_norm && c_simple != t_simple {
            return false;
        }
    }
    true
}

fn is_subtype(
    catalog: &Catalog,
    direct_parents: &[&str],
    target_jvm: &str,
    cache: &mut HashMap<String, bool>,
    expanded: &mut usize,
    budget: &Budget,
) -> Result<bool> {
    let mut stack: Vec<String> = direct_parents.iter().map(|s| (*s).to_owned()).collect();
    let mut visited = HashSet::new();
    while let Some(cur) = stack.pop() {
        budget.check()?;
        if cur == target_jvm {
            return Ok(true);
        }
        if let Some(&known) = cache.get(&cur) {
            if known {
                return Ok(true);
            }
            continue;
        }
        if visited.len() >= MAX_SUPERTYPES || !visited.insert(cur.clone()) {
            continue;
        }
        if *expanded >= MAX_EXPANDED_BYTES {
            break;
        }
        let fqn = cur.replace(['/', '$'], ".");
        let Some(loc) = catalog.get(&fqn).and_then(|p| {
            if p.binary() {
                Some(p.clone())
            } else {
                catalog.indexed_binary(&fqn, p)
            }
        }) else {
            cache.insert(cur, false);
            continue;
        };
        let Some(bytes) = catalog.archives.optional(&loc, budget)? else {
            cache.insert(cur, false);
            continue;
        };
        *expanded += bytes.len();
        let Ok(header) = classfile::declarations(&bytes, |_| {}) else {
            cache.insert(cur, false);
            continue;
        };
        let mut hit = false;
        for parent in header.parents {
            if parent == target_jvm || cache.get(parent).copied() == Some(true) {
                hit = true;
                break;
            }
            if !visited.contains(parent) {
                stack.push(parent.to_owned());
            }
        }
        if hit {
            cache.insert(cur, true);
            return Ok(true);
        }
    }
    for node in visited {
        cache.entry(node).or_insert(false);
    }
    Ok(false)
}
