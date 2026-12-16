//! Local changelists track pending Git paths without staging, unstaging or
//! modifying the working tree. Membership survives process restarts.
mod pending;
mod store;
use anyhow::{Context, Result, bail, ensure};
use rivo_core::{Budget, Project, slash};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub enum Request {
    List {
        include_files: bool,
        limit: usize,
    },
    Create {
        name: String,
        comment: Option<String>,
        activate: bool,
    },
    Activate {
        name: String,
    },
    Move {
        name: String,
        files: Vec<String>,
        comment: Option<String>,
        create: bool,
    },
    Delete {
        name: String,
    },
}

#[derive(Serialize, Deserialize)]
struct List {
    name: String,
    id: String,
    comment: Option<String>,
    read_only: bool,
}
impl List {
    fn new(name: String, comment: Option<String>) -> Self {
        Self {
            name,
            id: uuid::Uuid::new_v4().to_string(),
            comment: comment.filter(|s| !s.trim().is_empty()),
            read_only: false,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct State {
    lists: Vec<List>,
    active: String,
    membership: BTreeMap<String, String>,
}

impl State {
    fn index(&self, name: &str) -> Option<usize> {
        self.lists.iter().position(|l| l.name == name)
    }
    fn ensure_list(&mut self, name: &str, comment: Option<String>, create: bool) -> Result<bool> {
        if self.index(name).is_some() {
            return Ok(false);
        }
        ensure!(create, "Changelist '{name}' not found");
        ensure!(
            self.lists.len() < 1024 && comment.as_ref().is_none_or(|s| s.len() <= 65536),
            "Changelist limit exceeded"
        );
        self.lists.push(List::new(name.to_owned(), comment));
        Ok(true)
    }
    fn activate(&mut self, name: &str, result: &mut Value) {
        if self.active != name {
            result["previousActiveChangeList"] =
                std::mem::replace(&mut self.active, name.to_owned()).into();
        }
    }
    fn list(&self, include_files: bool, limit: usize) -> Result<Value> {
        ensure!(limit > 0, "maxFilesPerChangelist must be > 0");
        let mut contents = BTreeMap::<&str, Vec<&str>>::new();
        for (path, name) in &self.membership {
            contents.entry(name.as_str()).or_default().push(path);
        }
        let mut order = self.lists.iter().collect::<Vec<_>>();
        order.sort_by_key(|list| list.name != self.active);
        let items=order.into_iter().map(|list|{
            let files=contents.get(list.name.as_str()).map_or(&[][..],Vec::as_slice);
            let mut row=json!({"name":list.name,"id":list.id,"isActive":self.active==list.name,"isReadOnly":list.read_only,"changesCount":files.len()});
            if let Some(comment)=&list.comment {row["comment"]=comment.clone().into();}
            if include_files{
                row["files"]=json!(&files[..limit.min(files.len())]);
                if files.len()>limit{row["hasMoreFiles"]=true.into();}
            }
            row
        }).collect::<Vec<_>>();
        Ok(json!({"changeLists":items}))
    }
    fn apply(&mut self, p: &Project, op: Request) -> Result<Value> {
        let name = match &op {
            Request::List {
                include_files,
                limit,
            } => return self.list(*include_files, *limit),
            Request::Create { name, .. }
            | Request::Activate { name }
            | Request::Move { name, .. }
            | Request::Delete { name } => name.trim().to_owned(),
        };
        ensure!(!name.is_empty(), "Changelist name must not be blank");
        ensure!(
            name.len() <= 1024 && !name.chars().any(char::is_control),
            "Invalid changelist name"
        );
        match op {
            Request::List { .. } => unreachable!(),
            Request::Create {
                comment, activate, ..
            } => {
                let created = self.ensure_list(&name, comment, true)?;
                let id = &self.lists[self.index(&name).unwrap()].id;
                let mut result = json!({"name":name,"id":id,"created":created,"isActive":activate||self.active==name});
                if activate {
                    self.activate(&name, &mut result);
                }
                Ok(result)
            }
            Request::Activate { .. } => {
                self.ensure_list(&name, None, false)?;
                let mut result = json!({"name":name});
                self.activate(&name, &mut result);
                Ok(result)
            }
            Request::Move {
                files,
                comment,
                create,
                ..
            } => {
                ensure!(!files.is_empty(), "`files` must not be empty");
                ensure!(files.len() <= 65536, "Expected 1..65536 files");
                ensure!(
                    create || self.index(&name).is_some(),
                    "Changelist '{name}' not found. Pass createIfMissing=true to create it"
                );
                let created = self.ensure_list(&name, comment, create)?;
                ensure!(
                    !self.lists[self.index(&name).unwrap()].read_only,
                    "Cannot move changes to a read-only changelist"
                );
                let mut seen = BTreeSet::new();
                let mut moved = vec![];
                let mut unchanged = vec![];
                for requested in files {
                    if !seen.insert(requested.clone()) {
                        continue;
                    }
                    let path = slash(&p.resolve_uri(&requested)?);
                    if let Some(entry) = self.membership.get_mut(&path) {
                        entry.clone_from(&name);
                        moved.push(requested);
                    } else {
                        unchanged.push(requested)
                    }
                }
                if moved.is_empty() {
                    bail!("No pending changes found for: {}", unchanged.join(", "))
                }
                let mut result =
                    json!({"changeListName":name,"createdChangeList":created,"movedFiles":moved});
                if !unchanged.is_empty() {
                    result["filesWithoutPendingChanges"] = json!(unchanged);
                }
                Ok(result)
            }
            Request::Delete { .. } => {
                let index = self
                    .index(&name)
                    .with_context(|| format!("Changelist '{name}' not found"))?;
                ensure!(
                    name != self.active,
                    "Cannot delete the active changelist '{name}'. Make another changelist active first"
                );
                ensure!(
                    !self.lists[index].read_only,
                    "Cannot delete the read-only changelist '{name}'"
                );
                self.lists.remove(index);
                let mut count = 0;
                for group in self.membership.values_mut() {
                    if *group == name {
                        count += 1;
                        group.clone_from(&self.active);
                    }
                }
                let mut result = json!({"name":name,"movedChangesCount":count});
                if count > 0 {
                    result["movedTo"] = self.active.clone().into();
                }
                Ok(result)
            }
        }
    }
}

pub async fn execute(project: &Project, op: Request, budget: &Budget) -> Result<Value> {
    let store = store::Store::open(project, budget).await?;
    let mut state = store.read(project)?;
    let pending = pending::paths(project, budget).await?;
    let previous = std::mem::take(&mut state.membership);
    for (path, before) in pending {
        let membership = previous
            .get(&path)
            .or_else(|| before.as_ref().and_then(|s| previous.get(s)));
        state
            .membership
            .insert(path, membership.unwrap_or(&state.active).clone());
    }
    let value = state.apply(project, op)?;
    budget.check()?;
    store.write(&state)?;
    Ok(value)
}
