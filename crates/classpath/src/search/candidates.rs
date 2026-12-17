//! A name index can rule out an entry but cannot establish its source
//! position. Rank likely declarations before opening any class bodies.
use super::{Budget, Catalog, Location, Result, SymbolRank, SymbolSearch};

pub(super) struct Candidate {
    pub rank: SymbolRank,
    pub location: Location,
    pub stem: String,
    pub member: Option<String>,
}

pub(super) struct Window {
    pub hits: Vec<Candidate>,
    pub incomplete: bool,
    pub omitted: Option<SymbolRank>,
    limit: usize,
}

fn unnumbered(simple: &str) -> &str {
    simple.trim_start_matches(|c: char| c.is_ascii_digit())
}

impl Window {
    pub fn collect(
        db: &Catalog,
        query: &SymbolSearch<'_>,
        cap: usize,
        budget: &Budget,
    ) -> Result<Self> {
        let mut window = Self {
            hits: vec![],
            incomplete: false,
            omitted: None,
            limit: (cap * 4 + 256).min(8192),
        };
        window.incomplete = db.scan_symbols(
            query.member_anchor(),
            budget,
            |root, entry, stem, members| {
                let jvm = stem.rsplit('/').next().unwrap_or(stem);
                let nested = jvm.rsplit_once('$');
                let raw_name = nested.map_or(jvm, |(_, tail)| tail);
                let short = unnumbered(raw_name);
                let local = raw_name != short;
                let mut push = |rank, member| {
                    window.hits.push(Candidate {
                        rank,
                        location: Location {
                            root,
                            entry: entry.to_owned(),
                        },
                        stem: stem.to_owned(),
                        member,
                    });
                    if window.hits.len() >= 2 * window.limit {
                        window.trim();
                    }
                };
                if let Some(members) = members {
                    if local && query.qualified() {
                        return;
                    }
                    for name in members.split('\t') {
                        let Some(rank) = query.member_name(name) else {
                            continue;
                        };
                        let owner = if local {
                            short.to_owned()
                        } else {
                            stem.replace(['/', '$'], ".")
                        };
                        if let Some(hit) = query.member_match(name, rank, format!("{owner}.{name}"))
                        {
                            push(hit, Some(name.to_owned()));
                        }
                    }
                } else if !short.is_empty() && query.type_name(short).is_some() {
                    let owner = if local {
                        short.to_owned()
                    } else {
                        stem.replace(['/', '$'], ".")
                    };
                    // Verify the annotation flag and the numbered class's
                    // InnerClasses record against the actual class file later.
                    if let Some(hit) = query.type_match(short, &owner, nested.map(|_| jvm), true) {
                        push(hit, None);
                    }
                }
            },
        )?;
        window.trim();
        Ok(window)
    }

    fn trim(&mut self) {
        self.hits.sort_by(|a, b| a.rank.cmp(&b.rank));
        if let Some(first) = self.hits.get(self.limit)
            && self.omitted.as_ref().is_none_or(|old| first.rank < *old)
        {
            self.omitted = Some(first.rank.clone());
        }
        self.hits.truncate(self.limit);
    }
}
