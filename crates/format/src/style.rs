use anyhow::{Context, Result};
use globset::GlobBuilder;
use rivo_core::{Project, slash};
use roxmltree::{Document, ParsingOptions};
use std::{collections::BTreeMap, path::Path};

pub(super) struct Style {
    pub indent: String,
    pub eol: &'static str,
    pub trailing: bool,
    pub next_brace: bool,
    pub space_before_paren: bool,
}

impl Style {
    pub fn load(project: &Project, file: &Path, text: &str) -> Result<Self> {
        let mut props = BTreeMap::new();
        let json = file.extension().is_some_and(|s| s == "json");
        let mut next_brace = false;
        let mut space_before_paren = false;
        if let Some(source) = project.snapshot(".idea/codeStyles/Project.xml")? {
            let doc = Document::parse_with_options(
                &source,
                ParsingOptions {
                    nodes_limit: 100_000,
                    ..Default::default()
                },
            )?;
            let lang = match file.extension().and_then(|v| v.to_str()) {
                Some("kt" | "kts") => "kotlin",
                Some("java") => "JAVA",
                _ => "JSON",
            };
            for n in doc.descendants().filter(|n| n.has_tag_name("option")) {
                if n.ancestors().any(|p| {
                    p.attribute("language")
                        .is_some_and(|v| !v.eq_ignore_ascii_case(lang))
                }) {
                    continue;
                }
                let Some(v) = n.attribute("value") else {
                    continue;
                };
                match n.attribute("name") {
                    Some("INDENT_SIZE") => {
                        props.insert("indent_size".to_string(), v.to_owned());
                    }
                    Some("USE_TAB_CHARACTER") => {
                        props.insert(
                            "indent_style".into(),
                            if v == "true" { "tab" } else { "space" }.into(),
                        );
                    }
                    Some("BRACE_STYLE") => next_brace = v == "2",
                    Some("SPACE_BEFORE_METHOD_CALL_PARENTHESES") => {
                        space_before_paren = v == "true"
                    }
                    _ => {}
                }
            }
        }
        let mut layers = vec![];
        for dir in file.ancestors().skip(1) {
            if let Some(source) = project.snapshot(dir.join(".editorconfig"))? {
                let root = source
                    .lines()
                    .take_while(|s| !s.trim_start().starts_with('['))
                    .filter_map(|l| l.split_once('='))
                    .any(|(k, v)| {
                        k.trim().eq_ignore_ascii_case("root")
                            && v.trim().eq_ignore_ascii_case("true")
                    });
                layers.push((dir, source));
                if root {
                    break;
                }
            }
        }
        for (dir, source) in layers.into_iter().rev() {
            let rel = slash(file.strip_prefix(dir)?);
            let mut matches = false;
            for line in source
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.starts_with(['#', ';']))
            {
                if let Some(pattern) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                    let candidate = if pattern.contains('/') {
                        &rel
                    } else {
                        file.file_name()
                            .and_then(|s| s.to_str())
                            .context("Missing file name")?
                    };
                    matches = GlobBuilder::new(pattern.trim_start_matches('/'))
                        .literal_separator(true)
                        .build()?
                        .compile_matcher()
                        .is_match(candidate);
                } else if matches && let Some((k, v)) = line.split_once('=') {
                    let key = k.trim().to_ascii_lowercase();
                    if v.trim().eq_ignore_ascii_case("unset") {
                        props.remove(&key);
                    } else {
                        props.insert(key, v.trim().to_ascii_lowercase());
                    }
                }
            }
        }
        let value = |k: &str| props.get(k).map(String::as_str);
        let size = value("indent_size")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|v| (1..=16).contains(v))
            .unwrap_or(if json { 2 } else { 4 });
        let indent = if value("indent_style") == Some("tab") {
            "\t".into()
        } else {
            " ".repeat(size)
        };
        let eol = match value("end_of_line") {
            Some("lf") => "\n",
            Some("crlf") => "\r\n",
            _ if text.contains("\r\n") => "\r\n",
            _ => "\n",
        };
        let trailing = value("insert_final_newline")
            .map(|s| s == "true")
            .unwrap_or_else(|| text.ends_with('\n'));
        if let Some(brace) = value("ij_java_brace_style") {
            next_brace = brace == "next_line";
        }
        Ok(Self {
            indent,
            eol,
            trailing,
            next_brace,
            space_before_paren,
        })
    }
}
