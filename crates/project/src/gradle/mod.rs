mod catalog;
mod lexer;
use crate::{Dependency, Module, ProjectModel};
use anyhow::{Result, ensure};
use catalog::Catalog;
use lexer::{Token, statements, tokens};
use rivo_core::{Budget, Project, slash};
use std::collections::{BTreeMap, BTreeSet};

const SETTINGS: [&str; 2] = ["settings.gradle.kts", "settings.gradle"];
const BUILD: [&str; 2] = ["build.gradle.kts", "build.gradle"];
pub(crate) fn detect(p: &Project) -> bool {
    SETTINGS
        .into_iter()
        .chain(BUILD)
        .any(|name| p.root().join(name).is_file())
}

pub(crate) fn discover(
    p: &Project,
    root: &str,
    model: &mut ProjectModel,
    budget: &Budget,
) -> Result<()> {
    let mut name = root.to_owned();
    let mut children = BTreeSet::new();
    let mut redirects = BTreeMap::new();
    for settings in SETTINGS {
        if let Some(text) = p.snapshot(settings)? {
            let items = tokens(&text)?;
            statements(&items, |stack, s| {
                if !stack.is_empty() {
                    return;
                }
                let mut literals = s.iter().filter_map(|v| v.string());
                match s[0].word() {
                    Some("rootProject.name") => {
                        if let Some(value) = literals.next() {
                            name = value.into();
                        }
                    }
                    Some("include") => {
                        for module in literals {
                            if !module.contains('$') {
                                children.insert(module.trim_start_matches(':').to_string());
                            }
                        }
                    }
                    Some("project") if s.iter().any(|token| token.word() == Some("projectDir")) => {
                        if let (Some(project), Some(path)) = (literals.next(), literals.next()) {
                            redirects.insert(
                                project.trim_start_matches(':').to_owned(),
                                path.to_owned(),
                            );
                        }
                    }
                    _ => {}
                }
            });
            break;
        }
    }
    ensure!(children.len() <= 4096, "Too many Gradle modules");
    let catalog = if let Some(text) = p.snapshot("gradle/libs.versions.toml")? {
        catalog::read(&text).unwrap_or_else(|err| {
            model
                .warnings
                .push(format!("Invalid version catalog: {err}"));
            Catalog::default()
        })
    } else {
        Catalog::default()
    };
    let mut inherited = Module::new("", ".", "");
    let mut inherited_rank = 0;
    for (index, module_name) in std::iter::once(&name).chain(children.iter()).enumerate() {
        budget.check()?;
        let dir = if index == 0 {
            ".".to_string()
        } else {
            redirects
                .get(module_name)
                .cloned()
                .unwrap_or_else(|| module_name.replace(':', "/"))
        };
        let dir = p.relative(&dir)?;
        let mut module = Module::new(module_name, &slash(&dir), "");
        if index > 0 {
            module.group = inherited.group.clone();
            module.version = inherited.version.clone();
            module.java_version = inherited.java_version.clone();
            module.kotlin_configured = inherited.kotlin_configured;
            module.requires.clone_from(&inherited.requires);
            module.dependencies.clone_from(&inherited.dependencies);
        }
        let leaf = module_name.rsplit(':').next().unwrap_or(module_name);
        for file in BUILD
            .into_iter()
            .map(str::to_owned)
            .chain([format!("{leaf}.gradle"), format!("{leaf}.gradle.kts")])
        {
            let path = p.relative(dir.join(&file))?;
            if let Some(text) = p.snapshot(&path)? {
                module.build_file = slash(&path);
                let words = tokens(&text)?;
                if index == 0 {
                    inherited_rank = analyze(&mut inherited, &file, &catalog, &words, true, 0);
                    let count = inherited.dependencies.len() + inherited.requires.len();
                    ensure!(
                        count.saturating_mul(children.len()) <= 200_000,
                        "Too many inherited Gradle dependencies"
                    );
                }
                analyze(
                    &mut module,
                    &file,
                    &catalog,
                    &words,
                    false,
                    if index == 0 { 0 } else { inherited_rank },
                );
                break;
            }
        }
        model.modules.push(module);
    }
    Ok(())
}

fn analyze(
    module: &mut Module,
    file: &str,
    catalog: &Catalog,
    words: &[Token<'_>],
    children: bool,
    mut rank: u8,
) -> u8 {
    statements(words, |stack, s| {
        let stack = match stack {
            ["allprojects", tail @ ..] => tail,
            ["subprojects", tail @ ..] if children => tail,
            ["subprojects", ..] => return,
            _ if children => return,
            _ => stack,
        };
        let Some(key) = s[0].word() else { return };
        let mut literals = s.iter().filter_map(|v| v.string());
        if stack.last() == Some(&"plugins") || (stack.is_empty() && key == "apply") {
            let applied = !s
                .windows(2)
                .any(|pair| pair[0].word() == Some("apply") && pair[1].word() == Some("false"));
            let plugin = s.iter().find_map(|t| t.string());
            let kotlin = matches!(
                (key, plugin),
                ("kotlin", Some("jvm"))
                    | ("id" | "apply", Some("org.jetbrains.kotlin.jvm" | "kotlin"))
            );
            module.kotlin_configured |= applied && kotlin;
        }
        if stack.is_empty() {
            match key {
                "group" => module.group = literals.next().map(str::to_owned),
                "version" => module.version = literals.next().map(str::to_owned),
                _ => {}
            }
        }
        let priority = match key {
            "options.release" | "options.release.set" | "compileJava.options.release.set" => 3,
            "sourceCompatibility"
            | "targetCompatibility"
            | "java.sourceCompatibility"
            | "java.targetCompatibility" => 2,
            "jvmToolchain"
            | "languageVersion.set"
            | "languageVersion"
            | "java.toolchain.languageVersion.set" => 1,
            _ => 0,
        };
        if priority > 0
            && priority >= rank
            && let Some(version) = s[1..]
                .iter()
                .filter_map(|v| v.word().or_else(|| v.string()))
                .map(|s| s.trim_start_matches("JavaVersion.VERSION_"))
                .find(|s| s.starts_with(|c: char| c.is_ascii_digit()))
                .map(|s| s.replace('_', "."))
        {
            module.java_version = Some(version);
            rank = priority;
        }
        if stack.last() != Some(&"dependencies") || stack.contains(&"buildscript") {
            return;
        }
        if s.iter().any(|t| t.word() == Some("project")) {
            if let Some(target) = literals.next() {
                module.requires.push(target.trim_start_matches(':').into());
            }
            return;
        }
        let coord = s[1..].iter().find_map(|t| match t {
            Token::Text(s) if s.contains(':') => Some(*s),
            Token::Word(s) => catalog.get(*s).map(String::as_str),
            _ => None,
        });
        if let Some(raw) = coord {
            let mut chunks = raw.split(':');
            let (Some(group), Some(id)) = (chunks.next(), chunks.next()) else {
                return;
            };
            if group.is_empty() || id.is_empty() {
                return;
            }
            module.dependencies.push(Dependency::new(
                format!("{group}:{id}"),
                chunks.next().map(str::to_owned),
                key,
                file,
            ));
        } else if s.iter().any(|t| t.word() == Some("group")) {
            let part = |k: &str| {
                s.windows(3)
                    .find_map(|a| (a[0].word() == Some(k)).then(|| a[2].string()).flatten())
            };
            if let (Some(group), Some(id)) = (part("group"), part("name")) {
                module.dependencies.push(Dependency::new(
                    format!("{group}:{id}"),
                    part("version").map(str::to_owned),
                    key,
                    file,
                ));
            }
        }
    });
    rank
}
