//! Intern method signatures across chunks. A pool id is valid for exactly
//! one chunk. Do not combine overloads or count recursive frames twice.
use super::metrics::{Bytes, Contention};
use anyhow::{Result, ensure};
use rivo_java::Snapshot;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
struct Method {
    class_name: String,
    method_name: String,
    descriptor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_path: Option<String>,
}

fn source(db: &Snapshot, class: &str) -> Option<String> {
    let ty = match db.types_named(class) {
        [one] => *one,
        [] if class.contains('$') => {
            let dotted = class.replace('$', ".");
            let [one] = db.types_named(&dotted) else {
                return None;
            };
            if db.binary_name(*one) != class {
                return None;
            }
            *one
        }
        _ => return None,
    };
    Some(db.path(ty.file).to_string())
}

pub(super) fn class_name(s: &str) -> Result<String> {
    ensure!(
        s.len() <= 4096 && !s.chars().any(char::is_control),
        "Invalid JFR class name"
    );
    Ok(if s.starts_with('[') {
        rivo_java_se::descriptor::decode(s).unwrap_or_else(|| s.replace('/', "."))
    } else {
        s.replace('/', ".")
    })
}

pub(super) struct Catalog<'a> {
    db: &'a Snapshot,
    only_project: bool,
    current: HashMap<u64, Option<usize>>,
    index: HashMap<Arc<Method>, usize>,
    methods: Vec<Arc<Method>>,
    bytes: usize,
}

impl<'a> Catalog<'a> {
    pub fn new(db: &'a Snapshot, only_project: bool) -> Self {
        Self {
            db,
            only_project,
            current: HashMap::new(),
            index: HashMap::new(),
            methods: Vec::new(),
            bytes: 0,
        }
    }

    pub fn chunk(&mut self) {
        self.current.clear();
    }

    pub fn resolve<'s>(
        &mut self,
        id: u64,
        lookup: impl FnOnce(u64) -> Option<(&'s str, &'s str, &'s str)>,
    ) -> Result<Option<usize>> {
        if let Some(old) = self.current.get(&id) {
            return Ok(*old);
        }
        ensure!(
            self.current.len() < 131_072,
            "Too many JFR method references"
        );
        let result = if let Some((class, name, descriptor)) = lookup(id) {
            ensure!(
                name.len() <= 2048
                    && descriptor.len() <= 4096
                    && !name.chars().chain(descriptor.chars()).any(char::is_control),
                "Invalid JFR method name or descriptor"
            );
            let class_name = class_name(class)?;
            let file_path = source(self.db, &class_name);
            if self.only_project && file_path.is_none() {
                None
            } else {
                let method = Method {
                    class_name,
                    method_name: name.into(),
                    descriptor: descriptor.into(),
                    file_path,
                };
                if let Some(&old) = self.index.get(&method) {
                    Some(old)
                } else {
                    self.bytes += method.class_name.len()
                        + name.len()
                        + descriptor.len()
                        + method.file_path.as_ref().map_or(0, String::len);
                    ensure!(
                        self.methods.len() < 65536 && self.bytes <= 16 << 20,
                        "Too many distinct methods in JFR stacks"
                    );
                    let key = self.methods.len();
                    let method = Arc::new(method);
                    self.index.insert(method.clone(), key);
                    self.methods.push(method);
                    Some(key)
                }
            }
        } else {
            None
        };
        self.current.insert(id, result);
        Ok(result)
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Cpu {
    pub self_samples: u64,
    pub total_samples: u64,
    #[serde(skip)]
    pub last_sample: u64,
}

pub(super) trait Ranking: Serialize {
    fn rank(&self) -> (u128, u128);
}

impl Ranking for Cpu {
    fn rank(&self) -> (u128, u128) {
        (self.self_samples.into(), self.total_samples.into())
    }
}
impl Ranking for Bytes {
    fn rank(&self) -> (u128, u128) {
        let (a, b) = self.rank();
        (a.into(), b)
    }
}
impl Ranking for Contention {
    fn rank(&self) -> (u128, u128) {
        (self.rank(), 0)
    }
}

#[derive(Default)]
pub(super) struct Sites<T> {
    data: HashMap<usize, (T, BTreeMap<i32, u64>)>,
    lines: usize,
}
impl<T: Default + Ranking> Sites<T> {
    pub fn entry(&mut self, id: usize, line: i32) -> Result<&mut T> {
        let (data, lines) = self.data.entry(id).or_default();
        if line > 0 {
            let count = lines.entry(line).or_default();
            if *count == 0 {
                self.lines += 1;
                ensure!(
                    self.lines <= 262144,
                    "Too many sampled JFR source locations"
                );
            }
            *count += 1;
        }
        Ok(data)
    }

    pub fn top(&self, catalog: &Catalog<'_>, limit: usize) -> Vec<Value> {
        let mut ordered = self.data.iter().collect::<Vec<_>>();
        ordered.sort_unstable_by_key(|(id, (v, _))| (Reverse(v.rank()), &catalog.methods[**id]));
        ordered
            .into_iter()
            .take(limit)
            .map(|(&id, (value, lines))| {
                let mut node = json!(catalog.methods[id]);
                if let Some(obj) = node.as_object_mut()
                    && let Value::Object(m) = json!(value)
                {
                    obj.extend(m);
                }
                if let Some((&line, _)) = lines
                    .iter()
                    .max_by_key(|(line, count)| (*count, Reverse(*line)))
                {
                    node["line"] = json!(line);
                }
                node
            })
            .collect()
    }
}
impl Sites<Cpu> {
    pub fn already_seen(&self, id: usize, sample: u64) -> bool {
        self.data
            .get(&id)
            .is_some_and(|(cpu, _)| cpu.last_sample == sample)
    }
}
