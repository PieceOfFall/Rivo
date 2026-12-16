//! Resolve Java source names against the current frame and loaded classes.
use crate::vm::Vm;
use anyhow::{Result, bail, ensure};
use rivo_core::Budget;
use rivo_syntax::{Lang, syntax_tree};

fn imports(src: &str) -> Vec<String> {
    let Ok(tree) = syntax_tree(Lang::Java, src, &Budget::seconds(1)) else {
        return vec![];
    };
    let root = tree.root_node();
    let mut cursor = root.walk();
    root.named_children(&mut cursor)
        .filter(|node| node.kind() == "import_declaration")
        .filter_map(|node| {
            let mut c = node.walk();
            let name = node
                .named_children(&mut c)
                .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))?;
            let mut path = src[name.byte_range()].to_string();
            if node.named_children(&mut c).any(|n| n.kind() == "asterisk") {
                path.push_str(".*");
            }
            Some(path)
        })
        .take(512)
        .collect()
}

pub(in crate::values) fn object_descriptor(name: &str) -> String {
    format!("L{};", name.replace('.', "/"))
}

impl Vm {
    pub(in crate::values) fn resolve_class(&mut self, name: &str, current: u64) -> Result<u64> {
        let signature = self.resolve_signature(name, current)?;
        self.type_id(&signature)
    }

    pub(in crate::values) fn resolve_signature(
        &mut self,
        name: &str,
        current: u64,
    ) -> Result<String> {
        ensure!(
            name.len() <= 1024
                && name.split('.').count() <= 32
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.')),
            "Invalid Java class name"
        );
        let owner = self.class_name(current)?;
        let package = owner.rsplit_once('.').map_or("", |(p, _)| p);
        let nested = name.replace('.', "$");
        // A qualified source name can include one or more inner classes.
        if name.contains('.') {
            let mut candidate = name.to_string();
            loop {
                let sig = object_descriptor(&candidate);
                if self.loaded(&sig)?.is_some() {
                    return Ok(sig);
                }
                let Some(dot) = candidate.rfind('.') else {
                    break;
                };
                candidate.replace_range(dot..dot + 1, "$");
            }
        }
        let mut enclosing = owner.as_str();
        loop {
            let sig = object_descriptor(&format!("{enclosing}${nested}"));
            if self.loaded(&sig)?.is_some() {
                return Ok(sig);
            }
            let Some((parent, _)) = enclosing.rsplit_once('$') else {
                break;
            };
            enclosing = parent;
        }
        let first = name.split('.').next().unwrap_or(name);
        let imports = self
            .sources
            .java_text(&owner)
            .filter(|src| src.contains("import"))
            .map(|src| imports(&src))
            .unwrap_or_default();
        let explicit = imports
            .iter()
            .filter(|s| s.rsplit('.').next() == Some(first))
            .collect::<Vec<_>>();
        ensure!(explicit.len() <= 1, "Ambiguous imported class '{first}'");
        if let Some(full) = explicit.first() {
            let target = format!("{}{}", full, &nested[first.len()..]);
            let mut binary = target.clone();
            while let Some(dot) = binary.rfind('.') {
                let sig = object_descriptor(&binary);
                if self.loaded(&sig)?.is_some() {
                    return Ok(sig);
                }
                binary.replace_range(dot..dot + 1, "$");
            }
            return Ok(object_descriptor(&target));
        }
        let local = if package.is_empty() {
            nested.clone()
        } else {
            format!("{package}.{nested}")
        };
        let sig = object_descriptor(&local);
        if self.loaded(&sig)?.is_some() {
            return Ok(sig);
        }
        let mut found = None;
        for prefix in std::iter::once("java.lang")
            .chain(imports.iter().filter_map(|s| s.strip_suffix(".*")))
            .take(65)
        {
            let sig = object_descriptor(&format!("{prefix}.{nested}"));
            if self.loaded(&sig)?.is_some() {
                ensure!(
                    found.as_ref().is_none_or(|s| s == &sig),
                    "Ambiguous class '{name}'"
                );
                found = Some(sig);
            }
        }
        if let Some(sig) = found {
            return Ok(sig);
        }
        if name.contains('.') {
            return Ok(object_descriptor(name));
        }
        bail!("Class '{name}' is not loaded")
    }
}
