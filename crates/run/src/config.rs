use crate::{Configuration, Target};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use roxmltree::{Document, Node, ParsingOptions};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod links;
pub use links::{EntryPoint, option_links, validate_xml};

fn visit(
    p: &Project,
    budget: &Budget,
    mut inspect: impl FnMut(&std::path::Path, &str, Node<'_, '_>) -> Result<()>,
) -> Result<()> {
    let mut paths = vec![];
    for dir in [".run", ".idea/runConfigurations"] {
        paths.extend(
            p.direct_files(dir, budget)?
                .into_iter()
                .filter(|path| path.extension().is_some_and(|v| v == "xml")),
        );
    }
    paths.push(".idea/workspace.xml".into());
    ensure!(paths.len() <= 4096, "Too many run configuration files");
    let mut total = 0;
    for path in paths {
        budget.check()?;
        let Some(data) = p.snapshot(&path)? else {
            continue;
        };
        total += data.len();
        ensure!(
            total <= 64 * 1024 * 1024,
            "Run configuration files exceed 64 MiB"
        );
        let doc = Document::parse_with_options(
            &data,
            ParsingOptions {
                nodes_limit: 200_000,
                ..Default::default()
            },
        )
        .with_context(|| format!("Invalid run configuration XML: {}", path.display()))?;
        for node in doc
            .descendants()
            .filter(|n| n.has_tag_name("configuration") && n.attribute("default") != Some("true"))
        {
            budget.check()?;
            inspect(&path, &data, node)?;
        }
    }
    Ok(())
}

pub fn configurations(p: &Project, budget: &Budget) -> Result<Vec<Configuration>> {
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    visit(p, budget, |_, _, node| {
        if let Some(config) = read(node, p)
            && seen.insert((config.name.clone(), config.kind.clone()))
        {
            result.push(config);
            ensure!(result.len() <= 4096, "Too many run configurations");
        }
        Ok(())
    })?;
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}

fn read(node: Node<'_, '_>, p: &Project) -> Option<Configuration> {
    let name = node.attribute("name")?.to_string();
    let kind = node.attribute("type")?;
    let option = |key: &str| {
        node.descendants()
            .find(|n| n.has_tag_name("option") && n.attribute("name") == Some(key))
            .and_then(|n| n.attribute("value"))
            .map(|s| s.replace("$PROJECT_DIR$", &p.root().to_string_lossy()))
    };
    let options = |key: &str| {
        node.descendants()
            .find(|n| {
                (n.has_tag_name("option") && n.attribute("name") == Some(key))
                    || n.has_tag_name(key)
            })
            .into_iter()
            .flat_map(|n| n.descendants())
            .filter(|n| n.has_tag_name("option") && n.attribute("name").is_none())
            .filter_map(|n| n.attribute("value").map(str::to_string))
            .collect::<Vec<_>>()
    };
    let env = node
        .descendants()
        .filter(|n| n.has_tag_name("env"))
        .filter_map(|n| Some((n.attribute("name")?.into(), n.attribute("value")?.into())))
        .collect();
    let main = option("MAIN_CLASS_NAME").or_else(|| option("SPRING_BOOT_MAIN_CLASS"));
    let module = node
        .children()
        .find(|n| n.has_tag_name("module"))
        .and_then(|n| n.attribute("name"))
        .map(str::to_owned);
    let target = match kind {
        "Application"
        | "SpringBootApplicationConfigurationType"
        | "KotlinRunConfigurationType"
        | "KotlinRunConfiguration" => Target::Main(main?),
        "JUnit" | "TestNG" => Target::Test {
            class: main.or_else(|| option("CLASS_NAME"))?,
            method: option("METHOD_NAME").filter(|v| !v.is_empty()),
        },
        "MavenRunConfiguration" => Target::Maven(options("goals")),
        "GradleRunConfiguration" => Target::Gradle(options("taskNames")),
        _ => return None,
    };
    Some(Configuration {
        name,
        kind: kind.into(),
        target,
        module,
        env,
        args: option("PROGRAM_PARAMETERS").or_else(|| option("scriptParameters")),
        cwd: option("WORKING_DIRECTORY")
            .or_else(|| option("workingDirPath"))
            .or_else(|| option("externalProjectPath")),
        vm: option("VM_PARAMETERS").or_else(|| option("vmOptions")),
    })
}

fn sensitive(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    [
        "PASS",
        "TOKEN",
        "KEY",
        "SECRET",
        "CREDENTIAL",
        "AUTH",
        "PRIVATE",
        "COOKIE",
        "DSN",
        "DATABASE_URL",
    ]
    .iter()
    .any(|k| upper.contains(k))
}
impl Configuration {
    pub fn descriptor(&self) -> Value {
        let mut value = json!({"name":self.name,"description":self.kind,"supportsDynamicLaunchOverrides":self.supports_overrides()});
        if let Some(args) = &self.args {
            value["commandLine"] = if sensitive(args) { "<redacted>" } else { args }.into();
        }
        if let Some(dir) = &self.cwd {
            value["workingDirectory"] = dir.clone().into();
        }
        if !self.env.is_empty() {
            let scrubbed: BTreeMap<_, _> = self
                .env
                .iter()
                .map(|(k, v)| {
                    (
                        k,
                        if sensitive(k) || (v.contains("://") && v.contains('@')) {
                            "<redacted>"
                        } else {
                            v
                        },
                    )
                })
                .collect();
            value["environment"] = json!(scrubbed);
        }
        value
    }
    pub fn supports_overrides(&self) -> bool {
        matches!(self.target, Target::Main(_) | Target::Test { .. })
    }
}
