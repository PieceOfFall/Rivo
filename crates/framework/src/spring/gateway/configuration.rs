//! Static Spring Cloud Gateway configuration. Bind only route and
//! application fields. Never serialize URI credentials, headers or variables.
use super::{Request, id};
use crate::spring::config::{
    canonical,
    resources::{Declaration, Sink},
};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Modules<'a> = dyn Fn(&str) -> Option<String> + 'a;

#[derive(Default)]
pub(super) struct Spec {
    pub name: String,
    pub line: usize,
    pub source: Option<String>,
    pub args: BTreeMap<String, String>,
}
impl Spec {
    fn record(&mut self, field: &str, value: &str, line: usize) -> Result<()> {
        ensure!(self.args.len() <= 128, "Too many Gateway arguments");
        match field {
            "" => {
                let (key, values) = value.split_once('=').unwrap_or((value, ""));
                self.name = key.trim().into();
                self.line = line;
                self.args.insert(String::new(), values.trim().into());
            }
            "name" => {
                self.name = value.trim().into();
                self.line = line;
            }
            other => {
                if let Some(k) = other.strip_prefix("args.") {
                    self.args.insert(k.into(), value.trim().into());
                }
            }
        }
        Ok(())
    }
    pub fn label(&self) -> &str {
        if id(&self.name) {
            &self.name
        } else {
            "unknown"
        }
    }
    pub fn short(&self) -> Option<&str> {
        self.args.get("").map(String::as_str)
    }
    pub fn get(&self, key: &str, n: usize) -> Option<&str> {
        self.args
            .get(key)
            .or_else(|| self.args.get(&format!("genkey{n}")))
            .map(String::as_str)
    }
    pub fn values(&self, key: &str) -> Vec<&str> {
        if let Some(list) = self
            .short()
            .or_else(|| self.args.get(key).map(String::as_str))
        {
            return list
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
        }
        let mut values = self
            .args
            .iter()
            .filter_map(|(k, v)| {
                let n = k
                    .strip_prefix(key)
                    .and_then(|s| s.strip_prefix('[')?.strip_suffix(']'))
                    .or_else(|| k.strip_prefix("genkey"))?
                    .parse::<usize>()
                    .ok()?;
                Some((n, v.as_str()))
            })
            .collect::<Vec<_>>();
        values.sort_unstable();
        values.into_iter().map(|(_, value)| value).collect()
    }
}

#[derive(Default)]
pub(super) struct Definition {
    pub route_id: Option<String>,
    pub uri: String,
    pub line: usize,
    pub order: i32,
    pub conditional: bool,
    pub profiled: bool,
    pub filters: BTreeMap<usize, Spec>,
    pub predicates: BTreeMap<usize, Spec>,
}

fn index<'a>(key: &'a str, prefix: &str) -> Option<(usize, &'a str)> {
    let (n, field) = key
        .strip_prefix(prefix)?
        .strip_prefix('[')?
        .split_once(']')?;
    let n = n.parse::<usize>().ok()?;
    Some((n, field.strip_prefix('.').unwrap_or(field)))
}
impl Definition {
    fn record(&mut self, key: &str, value: &str, line: usize) -> Result<()> {
        if self.line == 0 {
            self.line = line;
        }
        match key {
            "id" => {
                self.route_id = id(value).then(|| value.into());
                self.line = line;
            }
            "uri" => self.uri = value.into(),
            "order" => {
                if let Ok(order) = value.parse() {
                    self.order = order
                } else {
                    self.conditional = true
                }
            }
            _ => {
                for (prefix, target) in [
                    ("predicates", &mut self.predicates),
                    ("filters", &mut self.filters),
                ] {
                    if let Some((n, field)) = index(key, prefix) {
                        ensure!(n < 256, "Too many Gateway predicates or filters");
                        target.entry(n).or_default().record(field, value, line)?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Slot {
    profile: bool,
    values: BTreeSet<String>,
    unknown: bool,
}
impl Slot {
    fn put(&mut self, value: &str, profile: bool, active: bool) {
        if !active {
            self.unknown = true;
            return;
        }
        if self.profile && !profile {
            return;
        }
        if !self.profile && profile {
            self.values.clear();
            self.profile = true;
        }
        self.values.insert(value.into());
    }
    pub fn exact(&self) -> Option<&str> {
        (!self.unknown && self.values.len() <= 1)
            .then(|| self.values.first().map_or("", String::as_str))
    }
}

#[derive(Default)]
pub(super) struct Application {
    pub name: Slot,
    pub context: Slot,
    pub mvc: Slot,
    pub reactive: Slot,
    pub defaults: BTreeMap<usize, Spec>,
    pub default_unknown: bool,
    defaults_profiled: bool,
}
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Source {
    pub module: String,
    pub path: String,
    pub doc: usize,
    pub namespace: String,
    pub n: usize,
}

pub(super) struct Registry<'a> {
    modules: &'a Modules<'a>,
    pub apps: BTreeMap<String, Application>,
    pub rules: BTreeMap<Source, Definition>,
    pub warnings: BTreeSet<String>,
    pub overrides: BTreeSet<(String, String)>,
    bytes: usize,
}
impl<'a> Registry<'a> {
    pub fn new(modules: &'a Modules<'a>) -> Self {
        Self {
            modules,
            apps: BTreeMap::new(),
            rules: BTreeMap::new(),
            warnings: BTreeSet::new(),
            overrides: BTreeSet::new(),
            bytes: 0,
        }
    }
    pub fn select(&self, src: &Source, row: &Definition, query: &Request<'_>) -> bool {
        query
            .route_id
            .is_none_or(|name| row.route_id.as_deref() == Some(name))
            && query.module.is_none_or(|name| src.module == name)
            && (row.profiled
                || !self
                    .overrides
                    .contains(&(src.module.clone(), src.namespace.clone())))
    }
}

impl Sink for Registry<'_> {
    fn unreadable(&mut self, path: &str) {
        if self.warnings.len() < 64 {
            self.warnings
                .insert(format!("Cannot inspect Gateway configuration in {path}"));
        }
    }
    fn setting(&mut self, d: Declaration<'_>) -> Result<()> {
        if d.active == Some(false) || d.path.split('/').any(|part| part == "test") {
            return Ok(());
        }
        let key = canonical(&d.setting.key);
        let Some((namespace, field)) = [
            "spring.cloud.gateway.server.webflux.",
            "spring.cloud.gateway.server.webmvc.",
            "spring.cloud.gateway.mvc.",
            "spring.cloud.gateway.",
            "",
        ]
        .iter()
        .find_map(|&prefix| key.strip_prefix(prefix).map(|s| (prefix, s))) else {
            return Ok(());
        };
        if namespace.is_empty()
            && !matches!(
                field,
                "spring.application.name"
                    | "server.servlet.contextpath"
                    | "spring.mvc.servlet.path"
                    | "spring.webflux.basepath"
            )
        {
            return Ok(());
        }
        let Some(module) = (self.modules)(d.path) else {
            return Ok(());
        };
        let value = d.setting.value.trim();
        self.bytes += key.len() + value.len() + d.path.len();
        ensure!(
            self.bytes <= 8 << 20 && self.apps.len() <= 4096,
            "Gateway configuration exceeds limits"
        );
        if value.len() > 4096 {
            self.unreadable(d.path);
            return Ok(());
        }
        let line = d.setting.line;
        let app = self.apps.entry(module.clone()).or_default();
        let profiled = !d.profile.is_empty();
        let known = d.active == Some(true);
        if namespace.is_empty() {
            let slot = match field {
                "spring.application.name" => &mut app.name,
                "server.servlet.contextpath" => &mut app.context,
                "spring.mvc.servlet.path" => &mut app.mvc,
                _ => &mut app.reactive,
            };
            slot.put(value, profiled, known);
        } else if let Some((n, extra)) = index(field, "defaultfilters") {
            ensure!(n < 256, "Too many default Gateway filters");
            if !known {
                app.default_unknown = true
            } else if profiled || !app.defaults_profiled {
                if profiled && !app.defaults_profiled {
                    app.defaults.clear();
                    app.defaults_profiled = true;
                }
                let filter = app.defaults.entry(n).or_default();
                filter.source = Some(d.path.into());
                filter.record(extra, value, line)?;
            }
        } else if let Some((n, extra)) = index(field, "routes") {
            ensure!(
                self.rules.len() <= 4096 && n < 4096,
                "Too many Gateway routes"
            );
            if known && profiled {
                self.overrides.insert((module.clone(), namespace.into()));
            }
            let source = Source {
                module,
                path: d.path.into(),
                doc: d.setting.doc,
                namespace: namespace.into(),
                n,
            };
            let route = self.rules.entry(source).or_default();
            route.conditional |= !known;
            route.profiled |= profiled;
            route.record(extra, value, line)?;
        }
        Ok(())
    }
}
