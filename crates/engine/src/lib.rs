//! Common application entry point for the CLI, MCP server, and future editor adapters.
pub mod schema;
mod tools;
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, CancellationToken, Project};
use schema::Access;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tools::{Binding, Invocation};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Profile {
    #[default]
    ReadOnly,
    Development,
    Autonomous,
}
#[derive(Default, Clone, Debug)]
pub struct Config {
    pub profile: Profile,
    pub enhanced: bool,
    pub router_only: bool,
    pub allow_tools: Vec<String>,
    pub allow_shell: bool,
    pub database_write: bool,
}

impl Config {
    fn permits(&self, name: &str, access: Access) -> bool {
        allowed(self, access)
            && (self.allow_tools.is_empty()
                || self
                    .allow_tools
                    .iter()
                    .any(|entry| entry == name || entry == "*")
                || (self.router_only && name == "execute_tool"))
    }
}

pub struct Workspace {
    pub project: Project,
    pub index: Arc<rivo_java::Index>,
    pub spring: rivo_framework::spring::Cache,
    pub mapstruct: rivo_framework::mapstruct::Cache,
    affected_runs: tokio::sync::Mutex<()>,
    pub runs: rivo_process::Supervisor,
    pub debugger: rivo_debug::Manager,
    pub database: rivo_database::Database,
    pub libraries: rivo_classpath::Libraries,
}
impl Workspace {
    pub fn open(root: &Path) -> Result<Self> {
        let project = Project::open(root)?;
        Ok(Self {
            index: Arc::new(rivo_java::Index::new(project.clone())),
            spring: Default::default(),
            mapstruct: Default::default(),
            affected_runs: Default::default(),
            runs: rivo_process::Supervisor::default(),
            debugger: rivo_debug::Manager::new(project.clone()),
            database: rivo_database::Database::new(project.clone()),
            libraries: rivo_classpath::Libraries::default(),
            project,
        })
    }
}

/// A host may attach a private title channel to one authenticated connection.
/// Never inherit it from a project, CLI arguments or MCP request fields.
#[derive(Default, Clone)]
pub struct Session {
    air_title: Option<tokio::sync::watch::Sender<String>>,
}
impl Session {
    pub fn private_air() -> (Self, tokio::sync::watch::Receiver<String>) {
        let (tx, rx) = tokio::sync::watch::channel(String::new());
        (
            Self {
                air_title: Some(tx),
            },
            rx,
        )
    }
}
/// Preserve the resolved target even when invoked through execute_tool.
/// Adapters can render its protocol text without parsing the command twice.
pub struct ToolReply {
    name: &'static str,
    pub value: Value,
}
impl ToolReply {
    pub fn idea_json(&self) -> serde_json::Result<String> {
        schema::wire_text::encode(self.name, &self.value)
    }
}

pub struct Engine {
    roots: Vec<Arc<Workspace>>,
    catalog: BTreeMap<&'static str, Binding>,
    pub config: Config,
}
impl Engine {
    pub fn new(roots: &[PathBuf], config: Config) -> Result<Arc<Self>> {
        ensure!(!roots.is_empty(), "At least one project is required");
        let roots = roots
            .iter()
            .map(|p| Workspace::open(p).map(Arc::new))
            .collect::<Result<Vec<_>>>()?;
        let mut catalog = BTreeMap::new();
        for tool in tools::bindings(&config) {
            if tool.enhanced && !config.enhanced {
                continue;
            }
            if !config.permits(tool.name, tool.access) {
                continue;
            }
            ensure!(
                catalog.insert(tool.name, tool).is_none(),
                "Duplicate tool definition"
            );
        }
        for name in &config.allow_tools {
            ensure!(
                name == "*" || catalog.contains_key(name.as_str()),
                "Tool unavailable or disabled by profile: {name}"
            );
        }
        Ok(Arc::new(Self {
            roots,
            catalog,
            config,
        }))
    }
    pub fn release_idle(&self, idle: Duration) {
        for ws in &self.roots {
            if ws.index.release_if_idle(idle) {
                ws.spring.release();
                ws.mapstruct.release();
            }
            ws.database.release_idle(idle);
            ws.libraries.release_if_idle(idle);
        }
    }
    pub fn descriptors(&self) -> Vec<Value> {
        self.catalog
            .values()
            .filter(|t| !self.config.router_only || t.name == "execute_tool")
            .map(|t| {
                let mut value = t.descriptor();
                if !self.config.enhanced {
                    schema::idea::annotate(t.name, &mut value);
                }
                if t.name == "execute_tool" && self.config.router_only {
                    let names = self
                        .catalog
                        .values()
                        .filter(|s| s.name != "execute_tool")
                        .map(|s| {
                            let args = s.input["properties"]
                                .as_object()
                                .unwrap()
                                .keys()
                                .filter(|k| *k != "projectPath")
                                .map(|key| format!("--{key}"))
                                .collect::<Vec<_>>()
                                .join(" ");
                            format!("{} {args}", s.name)
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    value["description"] = format!("{}\n{names}", t.description).into();
                }
                value
            })
            .collect()
    }
    pub fn enhanced(&self) -> bool {
        self.config.enhanced
    }
    pub fn exposed(&self, name: &str) -> bool {
        (!self.config.router_only || name == "execute_tool") && self.catalog.contains_key(name)
    }
    pub fn workspace(&self, path: Option<&str>) -> Result<Arc<Workspace>> {
        let Some(s) = path.filter(|p| !p.is_empty()) else {
            ensure!(
                self.roots.len() == 1,
                "Multiple projects are open. Provide projectPath"
            );
            return Ok(self.roots[0].clone());
        };
        let p = Path::new(s);
        let path = if p.is_absolute() {
            rivo_core::canonical_path(p)?
        } else {
            ensure!(self.roots.len() == 1, "Use an absolute projectPath");
            rivo_core::canonical_path(&self.roots[0].project.root().join(p))?
        };
        self.roots
            .iter()
            .filter(|w| path.starts_with(w.project.root()))
            .max_by_key(|w| w.project.root().components().count())
            .cloned()
            .context("Path is outside configured projects")
    }

    /// Routing always performs the same type, scope and permission checks as direct calls.
    fn resolve<'a>(&'a self, name: &str, args: Value) -> Result<(&'a Binding, Value)> {
        ensure!(self.exposed(name), "Tool '{name}' not found");
        let tool = &self.catalog[name];
        tool.validate(&args)?;
        if name != "execute_tool" {
            return Ok((tool, args));
        }
        let parts = shlex::split(string(&args, "command")?).context("Unterminated quote")?;
        let (name, flags) = parts.split_first().context("Command is empty")?;
        ensure!(name != "execute_tool", "Recursive dispatch is disabled");
        let target = self
            .catalog
            .get(name.as_str())
            .with_context(|| format!("Tool '{name}' not found"))?;
        let mut parsed = target.from_flags(flags)?;
        if let Some(p) = args.get("projectPath").filter(|p| !p.is_null()) {
            ensure!(
                parsed["projectPath"].is_null() || &parsed["projectPath"] == p,
                "Conflicting project paths"
            );
            parsed["projectPath"] = p.clone();
        }
        target.validate(&parsed)?;
        Ok((target, parsed))
    }

    pub async fn call(
        self: &Arc<Self>,
        name: &str,
        args: Value,
        cancel: CancellationToken,
    ) -> Result<Value> {
        self.call_in_session(name, args, cancel, Session::default())
            .await
    }

    pub async fn call_in_session(
        self: &Arc<Self>,
        name: &str,
        args: Value,
        cancel: CancellationToken,
        session: Session,
    ) -> Result<Value> {
        Ok(self
            .invoke_in_session(name, args, cancel, session)
            .await?
            .value)
    }

    pub async fn invoke_in_session(
        self: &Arc<Self>,
        name: &str,
        args: Value,
        cancel: CancellationToken,
        session: Session,
    ) -> Result<ToolReply> {
        let (tool, mut args) = self.resolve(name, args)?;
        if let Some(obj) = args.as_object_mut() {
            obj.retain(|_, v| !v.is_null());
        }
        let ws = self.workspace(args["projectPath"].as_str())?;
        let name = tool.name;
        let timeout = number(
            &args,
            "timeout",
            if (name.starts_with("search_") && name != "search_symbol")
                || (name == "skill_search" && args["mode"] != "symbol")
                || name == "list_directory_tree"
            {
                10_000
            } else {
                120_000
            },
        )?;
        let resume_now =
            name == "xdebug_control_session" && args["action"] == "RESUME" && timeout == 0;
        ensure!(
            resume_now || (1..=3_600_000).contains(&timeout),
            "Timeout must be in 1..=3600000 ms"
        );
        let budget = Budget::new(
            cancel,
            Duration::from_millis(if resume_now { 5000 } else { timeout as u64 }),
        );
        budget.check()?;
        let result = tool
            .invoke(Invocation {
                workspace: ws,
                database_write: self.config.database_write,
                enhanced: self.config.enhanced,
                session,
                name,
                args,
                budget,
            })
            .await?;
        #[cfg(debug_assertions)]
        if !self.config.enhanced {
            schema::idea::check(name, &result)?;
        }
        Ok(ToolReply {
            name,
            value: result,
        })
    }
}
fn allowed(config: &Config, access: Access) -> bool {
    match access {
        Access::Read => true,
        Access::Write | Access::Execute => config.profile >= Profile::Development,
        Access::Shell => {
            config.profile == Profile::Autonomous
                || (config.allow_shell && config.profile == Profile::Development)
        }
        Access::Database => config.profile >= Profile::Development,
    }
}
pub fn number(v: &Value, name: &str, default: usize) -> Result<usize> {
    if v[name].is_null() {
        return Ok(default);
    }
    usize::try_from(
        v[name]
            .as_u64()
            .with_context(|| format!("{name} must be a non-negative integer"))?,
    )
    .context("Number out of range")
}
pub fn string<'a>(v: &'a Value, name: &str) -> Result<&'a str> {
    v[name]
        .as_str()
        .with_context(|| format!("Missing string: {name}"))
}
