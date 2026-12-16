//! Honour Spring Java Format's Maven validation in an isolated source tree.
//! Never run the project's POM, Maven wrapper or build extensions when editing.
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_toolchain::commands;
use roxmltree::{Document, Node, ParsingOptions};
use std::{fs, path::PathBuf};

const PLUGIN: &str = "spring-javaformat-maven-plugin";
const GROUP: &str = "io.spring.javaformat";

fn child<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|n| n.has_tag_name(name))?
        .text()
        .map(str::trim)
}

fn configured(p: &Project) -> Result<Option<String>> {
    let Some(source) = p.snapshot("pom.xml")? else {
        return Ok(None);
    };
    if !source.contains(PLUGIN) {
        return Ok(None);
    }
    let doc = Document::parse_with_options(
        &source,
        ParsingOptions {
            nodes_limit: 150_000,
            ..Default::default()
        },
    )?;
    let plugin = doc.descendants().find(|n| {
        n.has_tag_name("plugin")
            && child(*n, "artifactId") == Some(PLUGIN)
            && child(*n, "groupId") == Some(GROUP)
            && !n
                .ancestors()
                .any(|n| n.has_tag_name("pluginManagement") || n.has_tag_name("profile"))
            && n.descendants()
                .any(|n| n.has_tag_name("goal") && n.text().is_some_and(|s| s.trim() == "validate"))
    });
    let Some(version) = plugin.and_then(|n| child(n, "version")) else {
        return Ok(None);
    };
    let version = if let Some(name) = version.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
        let props = doc
            .root_element()
            .children()
            .find(|n| n.has_tag_name("properties"));
        props
            .and_then(|node| child(node, name))
            .context("Cannot determine Spring Java Format version")?
    } else {
        version
    };
    ensure!(
        !version.is_empty()
            && version.len() <= 50
            && version.split('.').all(|part| !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))),
        "Invalid Spring Java Format version"
    );
    Ok(Some(version.to_owned()))
}

pub(super) struct Stage {
    dir: tempfile::TempDir,
    version: String,
}
impl Stage {
    pub(super) fn detect(project: &Project) -> Result<Option<Self>> {
        let Some(version) = configured(project)? else {
            return Ok(None);
        };
        let dir = tempfile::Builder::new().prefix("rivo-format-").tempdir()?;
        fs::write(
            dir.path().join("pom.xml"),
            "<project><modelVersion>4.0.0</modelVersion><groupId>rivo</groupId><artifactId>stage</artifactId><version>1</version></project>",
        )?;
        if let Some(options) = project.snapshot(".springjavaformatconfig")? {
            fs::write(dir.path().join(".springjavaformatconfig"), options)?;
        }
        fs::create_dir_all(dir.path().join("src/main/java"))?;
        Ok(Some(Self { dir, version }))
    }
    pub(super) fn path(&self, index: usize) -> PathBuf {
        self.dir
            .path()
            .join(format!("src/main/java/Source{index}.java"))
    }
    pub(super) async fn execute(&self, budget: &Budget) -> Result<()> {
        let stage = Project::open(self.dir.path())?;
        let mut cmd = commands::maven(&stage)?;
        cmd.arg("--offline")
            .arg(format!("{GROUP}:{PLUGIN}:{}:apply", self.version));
        let output = rivo_process::run(cmd, budget, 512 * 1024).await?;
        ensure!(
            output.success() && !output.timed_out,
            "Spring Java Format {} failed offline. Install the configured Maven plugin and its dependencies first.\n{}",
            self.version,
            output.text()
        );
        Ok(())
    }
}
