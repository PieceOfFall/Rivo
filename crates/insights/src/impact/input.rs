use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project, slash};
use rivo_framework::mybatis::Mapper;
use rivo_java::{Snapshot, SymbolId};
use rivo_syntax::{Kind, Lang};
use std::{collections::BTreeSet, path::Path};

pub enum Source {
    Symbol(String),
    Files(Vec<String>),
    Changes(Vec<String>),
}

#[derive(Default)]
pub(super) struct Seeds {
    pub symbols: BTreeSet<SymbolId>,
    pub files: BTreeSet<String>,
    pub warnings: Vec<String>,
}

pub async fn pending(project: &Project, budget: &Budget) -> Result<Vec<String>> {
    let mut files = BTreeSet::new();
    let repos = rivo_vcs::roots(project, budget)?;
    ensure!(
        !repos.is_empty(),
        "Provide symbolFqn or filePaths for a project without Git"
    );
    let opts = rivo_vcs::Options {
        untracked: true,
        ignored: false,
        limit: 1000,
    };
    for root in repos {
        budget.check()?;
        let status = rivo_vcs::status(project, &root, &opts, budget).await?;
        ensure!(
            status["hasMoreEntries"] != true,
            "Too many pending changes. Supply filePaths explicitly"
        );
        for change in status["entries"].as_array().context("Invalid Git status")? {
            let path = change["pathRelativeToRepository"]
                .as_str()
                .context("Missing path in Git status")?;
            files.insert(slash(&project.relative(root.join(path))?));
            ensure!(
                files.len() <= 1000,
                "Too many changes. Supply filePaths explicitly"
            );
        }
    }
    Ok(files.into_iter().collect())
}

impl Seeds {
    pub fn collect(source: Source, p: &Project, db: &Snapshot, budget: &Budget) -> Result<Self> {
        let mut out = Self::default();
        let paths = match source {
            Source::Symbol(query) => {
                let id = db.lookup(&query)?;
                out.files.insert(db.path(id.file).into());
                out.symbols.insert(id);
                return Ok(out);
            }
            Source::Files(paths) => {
                ensure!(!paths.is_empty(), "filePaths cannot be empty");
                paths
            }
            Source::Changes(paths) => paths,
        };
        ensure!(paths.len() <= 1000, "Too many changed files");
        for input in paths {
            budget.check()?;
            let rel = p.resolve_uri(&input)?;
            let path = slash(&rel);
            if !out.files.insert(path.clone()) {
                continue;
            }
            if Lang::for_path(&path).is_some() {
                if let Ok(file) = db.file(&path) {
                    for (index, s) in db.unit(file).symbols.iter().enumerate() {
                        if s.kind != Kind::Local {
                            out.symbols.insert(SymbolId {
                                file,
                                local: index as u32,
                            });
                        }
                    }
                } else {
                    out.warn(format!("Deleted, excluded or not indexed: {path}"));
                }
            } else if rel.extension().is_some_and(|e| e == "xml") {
                out.mapper(p, db, &rel, budget)?;
            } else {
                out.warn(format!("No source declaration for {path}"));
            }
            ensure!(
                out.symbols.len() <= 50_000,
                "Too many declarations. Narrow the change selection"
            );
        }
        Ok(out)
    }

    fn warn(&mut self, message: String) {
        if self.warnings.len() < 50 {
            self.warnings.push(message);
        }
    }

    fn mapper(&mut self, p: &Project, db: &Snapshot, path: &Path, budget: &Budget) -> Result<()> {
        let Ok(xml) = p.text(path) else {
            self.warn(format!("Cannot read {}", slash(path)));
            return Ok(());
        };
        let Some(mapper) = Mapper::parse(&xml, budget)? else {
            self.warn(format!("No MyBatis namespace in {}", slash(path)));
            return Ok(());
        };
        let ns = &mapper.namespace.text;
        let [owner] = db.types_named(ns) else {
            self.warn(format!("Missing or ambiguous mapper type {ns}"));
            return Ok(());
        };
        for stmt in &mapper.statements {
            budget.check()?;
            let mut count = 0;
            for &method in db.named(&stmt.id) {
                if db.symbol(method).kind == Kind::Method && db.owner_type(method) == Some(*owner) {
                    count += 1;
                    self.symbols.insert(method);
                }
            }
            if count == 0 {
                self.warn(format!("No method for {ns}.{}", stmt.id));
            }
            if count > 1 {
                self.warn(format!(
                    "Multiple overloads for {ns}.{} included as candidates",
                    stmt.id
                ));
            }
        }
        Ok(())
    }
}
