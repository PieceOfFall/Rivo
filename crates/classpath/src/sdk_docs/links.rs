//! Resolve Javadoc references against the same platform API as the caller.
//! A name without a parameter list may denote a field or an unambiguous
//! method. Avoid assigning an arbitrary overload to ambiguous text.
use super::Doc;
use rivo_java::documentation::{code_link, type_link};
use rivo_java_se::generics::{self, Class, Method, Signature, Type};

fn erased(t: &Type, signature: &Signature, class: &Class) -> String {
    let base = if t.variable {
        signature
            .parameters
            .iter()
            .chain(&class.parameters)
            .find(|p| p.name == t.name)
            .and_then(|p| p.bounds.first())
            .filter(|t| !t.variable)
            .map_or("java.lang.Object", |t| t.name.as_str())
    } else {
        &t.name
    };
    format!("{base}{}", "[]".repeat(t.dimensions))
}

pub(super) fn inputs(class: &Class, method: &Method) -> Option<Vec<String>> {
    let signature = method.signature()?;
    Some(
        signature
            .inputs
            .iter()
            .map(|t| erased(t, signature, class))
            .collect(),
    )
}

fn split_label(raw: &str) -> (&str, &str) {
    let raw = raw.trim();
    let mut depth = 0usize;
    for (i, ch) in raw.char_indices() {
        match ch {
            '(' | '<' => depth += 1,
            ')' | '>' => depth = depth.saturating_sub(1),
            _ if depth == 0 && ch.is_whitespace() => return (&raw[..i], raw[i..].trim()),
            _ => {}
        }
    }
    (raw, "")
}

impl Doc<'_> {
    fn short<'a>(&self, fqn: &'a str) -> &'a str {
        if fqn == self.target.owner
            || self
                .target
                .owner
                .strip_prefix(fqn)
                .is_some_and(|rest| rest.starts_with('.'))
        {
            return fqn.rsplit('.').next().unwrap_or(fqn);
        }
        fqn.strip_prefix("java.lang.")
            .filter(|name| !name.contains('.'))
            .unwrap_or(fqn)
    }

    fn declaring_method(
        &self,
        owner: &str,
        name: &str,
        params: Option<&[String]>,
    ) -> Option<(String, Vec<String>)> {
        use std::collections::{HashSet, VecDeque};
        let mut queue = VecDeque::from([owner.to_owned()]);
        let mut seen = HashSet::new();
        while let Some(fqn) = queue.pop_front() {
            if !seen.insert(fqn.clone()) {
                continue;
            }
            if seen.len() > 48 || self.budget.check().is_err() {
                return None;
            }
            let Some(class) = generics::class(&fqn, self.release) else {
                continue;
            };
            let mut choices = class
                .methods(name)
                .filter_map(|method| inputs(&class, method))
                .filter(|args| params.is_none_or(|p| p == args.as_slice()));
            if let Some(first) = choices.next() {
                if choices.next().is_some() {
                    return None;
                }
                return Some((fqn, first));
            }
            queue.extend(
                class
                    .parents
                    .iter()
                    .filter(|p| !class.interface || p.name != "java.lang.Object")
                    .map(|p| p.name.clone()),
            );
        }
        None
    }

    fn member(&self, owner: &str, member: &str, label: &mut String) -> String {
        if !label.is_empty() {
            label.push('.');
        }
        let (name, params) = match member.split_once('(') {
            Some((name, raw)) => {
                let args = raw.trim_end_matches(')').trim();
                let params: Vec<_> = args
                    .split(',')
                    .filter(|s| !s.trim().is_empty())
                    .map(|t| self.qualified(t.trim()))
                    .collect();
                (name, Some(params))
            }
            None => (member, None),
        };
        *label += name;
        let explicit = params.is_some();
        let resolved = self.declaring_method(owner, name, params.as_deref());
        let mut target = format!(
            "{}#{name}",
            resolved.as_ref().map_or(owner, |(origin, _)| origin)
        );
        let full = params.or_else(|| resolved.map(|(_, args)| args));
        if let Some(args) = full {
            target += &format!("({})", args.join(", "));
            if explicit {
                let names = args.iter().map(|t| self.short(t)).collect::<Vec<_>>();
                *label += &format!("({})", names.join(", "));
            }
        }
        target
    }

    pub(super) fn link(&self, spec: &str, plain: bool, in_code: bool) -> String {
        let (reference, caption) = split_label(spec);
        let (ty, member) = match reference.split_once('#') {
            Some((owner, name)) => (owner, Some(name)),
            None => (reference, None),
        };
        let owner = if ty.is_empty() {
            self.target.owner.clone()
        } else if let Some(name) = self.resolve(ty.split('<').next().unwrap_or(ty)) {
            name
        } else {
            return if caption.is_empty() {
                reference.to_owned()
            } else {
                caption.to_owned()
            };
        };
        let mut label = if ty.is_empty() && member.is_some() {
            String::new()
        } else {
            self.short(&owner).to_owned()
        };
        let target = match member {
            Some(name) => self.member(&owner, name, &mut label),
            None => owner,
        };
        let shown = if caption.is_empty() { &label } else { caption };
        if plain {
            format!("[{shown}](psi_element://{target})")
        } else if in_code {
            type_link(shown, &target)
        } else {
            code_link(shown, &target)
        }
    }

    pub(super) fn href(&self, url: &str) -> Option<String> {
        let (path, anchor) = url.split_once('#').unwrap_or((url, ""));
        let mut parts: Vec<_> = self.file.unit.package.split('.').collect();
        let mut name = path;
        if let Some(abs) = path.strip_prefix("{@docRoot}/") {
            parts.clear();
            name = abs;
        }
        while let Some((head, rest)) = name.split_once('/') {
            match head {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                _ => parts.push(head),
            }
            name = rest;
        }
        let base = match name {
            "package-summary.html" => parts.join("."),
            "" => self.target.owner.clone(),
            _ => {
                parts.push(name.strip_suffix(".html")?);
                let ty = parts.join(".");
                if !rivo_java_se::is_platform_type(&ty) {
                    return None;
                }
                ty
            }
        };
        Some(if anchor.is_empty() {
            base
        } else {
            format!("{base}###{anchor}")
        })
    }
}
