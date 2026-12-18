//! Launch plans are independent of MCP and can also be used by a future
//! editor adapter or debugger. Overrides are applied to in-memory copies only.
pub mod affected;
mod config;
mod launch;
mod points;
mod selection;

pub use config::{EntryPoint, configurations, option_links, validate_xml};
pub use launch::{LaunchBuildError, prepare};
pub use points::{
    PointStyle, RunPoint, is_main, is_spring_boot_app, is_test, run_points,
    spring_boot_configurations,
};

use anyhow::{Result, bail, ensure};
use rivo_core::{Budget, Project};
use rivo_java::Index;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub enum Target {
    Main(String),
    Test {
        class: String,
        method: Option<String>,
    },
    Maven(Vec<String>),
    Gradle(Vec<String>),
}
#[derive(Clone)]
pub struct Configuration {
    pub name: String,
    pub kind: String,
    pub target: Target,
    pub module: Option<String>,
    pub args: Option<String>,
    pub cwd: Option<String>,
    pub env: BTreeMap<String, String>,
    pub vm: Option<String>,
}
impl std::fmt::Debug for Configuration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Configuration")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}
impl Configuration {
    pub fn temporary(name: String, kind: &str, target: Target) -> Self {
        Self {
            name,
            kind: kind.into(),
            target,
            module: None,
            args: None,
            cwd: None,
            env: BTreeMap::new(),
            vm: None,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RunRequest {
    pub configuration_name: Option<String>,
    pub file_path: Option<String>,
    pub line: Option<i64>,
    pub wait_for_exit: Option<bool>,
    pub timeout: Option<u64>,
    pub program_arguments: Option<String>,
    pub working_directory: Option<String>,
    pub envs: Option<BTreeMap<String, String>>,
}
impl RunRequest {
    pub fn resolve(&self, p: &Project, index: &Index, budget: &Budget) -> Result<Configuration> {
        let name = self
            .configuration_name
            .as_deref()
            .filter(|name| !name.trim().is_empty());
        let file = self
            .file_path
            .as_deref()
            .filter(|file| !file.trim().is_empty());
        let mut config = match (name, file, self.line) {
            (Some(name), None, None) => selection::named(p, index, name, budget)?,
            (Some(_), _, _) => {
                bail!("Pass either configurationName or filePath + line, but not both.")
            }
            (None, Some(file), Some(line)) => selection::at_line(p, index, file, line, budget)?,
            (None, None, None) => bail!("Pass either configurationName or filePath + line."),
            _ => bail!("Pass both filePath and line together, or use configurationName."),
        };
        if self.envs.is_some()
            || self.program_arguments.is_some()
            || self.working_directory.is_some()
        {
            ensure!(
                config.supports_overrides(),
                "This configuration does not support dynamic launch overrides"
            );
        }
        for (raw, key) in [
            (&self.program_arguments, &mut config.args),
            (&self.working_directory, &mut config.cwd),
        ] {
            if let Some(v) = raw
                && !v.is_empty()
            {
                *key = (!v.trim().is_empty()).then(|| v.clone());
            }
        }
        if let Some(env) = &self.envs {
            ensure!(env.len() <= 512, "Too many environment variables");
            for (name, value) in env {
                ensure!(
                    !name.contains(['=', '\0']) && !name.is_empty() && !value.contains('\0'),
                    "Invalid environment override"
                );
                config.env.insert(name.clone(), value.clone());
            }
        }
        Ok(config)
    }
}
