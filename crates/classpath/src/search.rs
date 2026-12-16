use crate::{Libraries, archive::Location, catalog::Catalog, classfile};
use anyhow::Result;
use rivo_core::{Budget, Project, Search, search_result};
use rivo_syntax::Kind;
use serde_json::{Value, json};

struct Term<'a> {
    raw: &'a str,
    folded: String,
    simple_ascii: bool,
}

impl<'a> Term<'a> {
    fn new(raw: &'a str) -> Self {
        Self {
            raw,
            folded: raw.to_lowercase(),
            simple_ascii: raw.is_ascii() && !raw.contains('.'),
        }
    }

    fn rank(&self, name: &str) -> u8 {
        let tail = name.rsplit('.').next().unwrap_or(name);
        if name == self.raw || tail == self.raw {
            return 0;
        }
        let q = self.folded.as_str();
        if self.simple_ascii && name.is_ascii() {
            if tail.eq_ignore_ascii_case(q) {
                return 1;
            }
            if [name, tail].into_iter().any(|s| {
                s.get(..q.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(q))
            }) {
                return 2;
            }
            if tail.len() < q.len() {
                return 4;
            }
            return if tail.to_ascii_lowercase().contains(q) {
                3
            } else {
                4
            };
        }
        let lower = name.to_lowercase();
        let tail = lower.rsplit('.').next().unwrap_or(&lower);
        if lower == q || tail == q {
            1
        } else if lower.starts_with(q) || tail.starts_with(q) {
            2
        } else if (q.contains('.') && lower.contains(q)) || tail.contains(q) {
            3
        } else {
            4
        }
    }
}

impl Catalog {
    fn locations(
        &self,
        name: &str,
        loc: &Location,
        member: Option<&str>,
        budget: &Budget,
    ) -> Result<Vec<Value>> {
        let path = self.archives.path(loc);
        let member = member.map(Term::new);
        if loc.binary() {
            if let Some(m) = &member {
                let bytes = self.archives.content(loc, budget)?;
                if !classfile::members(&bytes)?
                    .into_iter()
                    .any(|n| m.rank(n) < 4)
                {
                    return Ok(vec![]);
                }
            }
            return Ok(vec![json!({"filePath":path})]);
        }
        let Some(decl) = self
            .archives
            .signature(name, loc, rivo_core::MAX_FILE_BYTES, budget)?
        else {
            return Ok(vec![]);
        };
        let unit = decl.unit;
        let mut hits = vec![];
        for (id, symbol) in unit.symbols.iter().enumerate() {
            if symbol.kind == Kind::Local {
                continue;
            }
            let score = if let Some(m) = &member {
                if m.rank(&symbol.name) == 4 || !unit.fqn(id).starts_with(&format!("{name}.")) {
                    continue;
                }
                m.rank(&symbol.name)
            } else {
                if !symbol.kind.is_type() || unit.fqn(id) != name {
                    continue;
                }
                0
            };
            let mut pos = json!(symbol.declaration);
            pos["filePath"] = path.clone().into();
            hits.push((score, pos));
        }
        hits.sort_by_key(|x| x.0);
        Ok(hits.into_iter().map(|(_, p)| p).collect())
    }
}

impl Libraries {
    pub fn search(
        &self,
        project: &Project,
        request: &Search,
        mut project_hits: Value,
        budget: &Budget,
    ) -> Result<Value> {
        let cap = request.cap()?;
        let scope = request.scope()?;
        let query = request.q.trim();
        let mut items = project_hits["items"]
            .take()
            .as_array()
            .cloned()
            .unwrap_or_default();
        if items.len() >= cap && project_hits["more"] == true {
            let mut result = search_result(items, cap, None);
            result["more"] = true.into();
            return Ok(result);
        }
        let catalog = self.index(project, budget)?;
        let term = Term::new(query);
        let split = query
            .rsplit_once('.')
            .map(|(owner, member)| (Term::new(owner), member));
        let mut candidates = Vec::new();
        let needle = split
            .as_ref()
            .map(|(owner, _)| owner.folded.as_str())
            .filter(|owner| term.folded.starts_with(owner))
            .unwrap_or(&term.folded);
        catalog.classes.candidates(needle, budget, |name, loc| {
            let score = term.rank(name);
            if score < 4 {
                candidates.push((score, name, loc, None));
            }
            if let Some((owner, method)) = &split
                && !method.is_empty()
                && owner.rank(name) <= 1
            {
                candidates.push((1, name, loc, Some(*method)));
            }
        })?;
        candidates.sort_by_key(|(score, name, ..)| (*score, !name.starts_with("java."), *name));
        let mut failed = catalog.skipped;
        let mut inspected = 0;
        for (_, name, loc, member) in candidates {
            if items.len() > cap {
                break;
            }
            let path = catalog.archives.path(loc);
            if !scope.matches_archive(&path, &loc.entry) {
                continue;
            }
            if inspected >= 32 && member.is_none() {
                items.push(json!({"filePath":path}));
                continue;
            }
            inspected += 1;
            match catalog.locations(name, loc, member, budget) {
                Ok(found) => items.extend(found),
                Err(_) => {
                    budget.check()?;
                    failed += 1;
                }
            }
        }
        let mut partial = false;
        if split.is_none() && items.len() <= cap {
            let matches = catalog.find_members(query, &scope, budget)?;
            partial = matches.incomplete;
            for (name, loc) in matches.hits {
                if items.len() > cap {
                    break;
                }
                if budget.remaining().as_millis() < 300 {
                    partial = true;
                    break;
                }
                if loc.binary()
                    && items
                        .iter()
                        .any(|i| i["filePath"].as_str() == Some(&catalog.archives.path(loc)))
                {
                    continue;
                }
                match catalog.locations(name, loc, Some(query), budget) {
                    Ok(found) => items.extend(found),
                    Err(_) => {
                        budget.check()?;
                        failed += 1;
                    }
                }
            }
        }
        let reason = if partial {
            Some("Library member search was incomplete. Qualify the name or retry as indexes warm up.".to_string())
        } else if failed > 0 {
            Some(format!(
                "Could not read {failed} library archives or entries"
            ))
        } else {
            None
        };
        Ok(search_result(items, cap, reason.as_deref()))
    }
}
