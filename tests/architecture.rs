//! Enforce inward dependencies, domain ownership and documentation on every
//! workspace build. A new crate gets a deliberate home in the layer map.
use anyhow::{Result, ensure};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const LAYERS: &[&[&str]] = &[
    &["core", "jdwp"],
    &["process", "syntax", "project", "db-core", "java-se"],
    &["java", "vcs", "toolchain", "db-sql", "db-nosql", "data"],
    &["j2k", "framework", "inspection-kts", "run", "classpath"],
    &["inspect", "database"],
    &["format", "refactor", "coverage", "debug", "profiler"],
    &["insights"],
    &["engine"],
    &["mcp"],
    &["rivo"],
];

#[test]
fn workspace_modules_have_an_owner_and_dependencies_point_inward() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let command = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--offline",
            "--locked",
            "--no-deps",
            "--format-version=1",
        ])
        .current_dir(root)
        .output()?;
    ensure!(
        command.status.success(),
        "{}",
        String::from_utf8_lossy(&command.stderr)
    );
    let metadata: Value = serde_json::from_slice(&command.stdout)?;
    let map = fs::read_to_string(root.join("docs/ARCHITECTURE.md"))?;
    let members = metadata["packages"].as_array().unwrap();
    let mut layers = BTreeMap::new();
    for (layer, names) in LAYERS.iter().enumerate() {
        for name in *names {
            assert!(
                layers.insert(*name, layer).is_none(),
                "duplicate layer for {name}"
            );
        }
    }
    for package in members {
        let name = package["name"].as_str().unwrap();
        let module = name.strip_prefix("rivo-").unwrap_or(name);
        let layer = *layers
            .get(module)
            .unwrap_or_else(|| panic!("Add {name} to the architecture map"));
        let path = if name == "rivo" {
            "src".to_owned()
        } else {
            format!("crates/{module}")
        };
        assert!(
            map.contains(&format!("](../{path})")),
            "Document the responsibility of {path}"
        );
        for dependency in package["dependencies"].as_array().unwrap() {
            if !dependency["kind"].is_null() {
                continue;
            }
            let target = dependency["name"].as_str().unwrap();
            if let Some(module) = target.strip_prefix("rivo-") {
                assert!(
                    layers[module] < layer,
                    "{name} must not reach into {target}"
                );
            }
            if layer <= layers["engine"] {
                assert!(
                    !matches!(target, "rmcp" | "axum" | "clap"),
                    "{name} must stay independent of CLI and MCP transport"
                );
            }
        }
    }
    assert_eq!(
        layers.len(),
        members.len(),
        "Remove stale modules from the architecture map"
    );
    Ok(())
}
