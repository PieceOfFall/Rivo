//! Java declaration and documentation formatting for the IDEA wire view.
mod comment;
mod declarations;
use declarations::{AnnotationSite, modifiers};
mod expressions;
mod indent;
mod types;

use crate::{Definition, Resolver, Snapshot, SymbolId};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_syntax::{Annotation, Kind, Lang};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashSet},
    path::Path,
};

use crate::documentation::{AnnotationStyle, NBSP, code_link, inferred, type_link};

struct Doc<'a> {
    db: &'a Snapshot,
    id: SymbolId,
    text: &'a str,
    tree: std::cell::OnceCell<tree_sitter::Tree>,
    indent_size: std::cell::OnceCell<usize>,
    resolver: Resolver<'a>,
    project: &'a Project,
    budget: &'a Budget,
    library: &'a dyn crate::documentation::DocLibrary,
    annotation_style: &'a dyn Fn(&str) -> Option<AnnotationStyle>,
    in_file_scope: &'a dyn Fn(&str) -> bool,
}

impl Snapshot {
    #[allow(clippy::too_many_arguments)]
    pub fn java_info(
        &self,
        project: &Project,
        d: Definition,
        include_declaration: bool,
        budget: &Budget,
        library: &dyn crate::documentation::DocLibrary,
        annotation_style: &dyn Fn(&str) -> Option<AnnotationStyle>,
        in_file_scope: &dyn Fn(&str) -> bool,
    ) -> Result<Value> {
        let source = &self.files[d.symbol.file as usize];
        let text = source.checked_text(project)?;
        let mut value = if include_declaration {
            self.symbol_info_from(&text, d, 1)?
        } else {
            json!({})
        };
        if source.unit.lang != Lang::Java {
            if !include_declaration {
                value["documentation"] =
                    self.symbol_info_from(&text, d, 1)?["documentation"].take();
            }
            return Ok(value);
        }
        let doc = Doc {
            db: self,
            id: d.symbol,
            text: &text,
            tree: Default::default(),
            indent_size: Default::default(),
            resolver: Resolver::new(self),
            project,
            budget,
            library,
            annotation_style,
            in_file_scope,
        };
        let markdown = doc.render(d.parameter)?;
        ensure!(markdown.len() <= 1_048_576, "Documentation exceeds 1 MiB");
        value["documentation"] = markdown.into();
        Ok(value)
    }

    /// Resolve a cursor placed on a Java declaration keyword (`class`, `public`,
    /// `extends`, `implements`, `throws`, `void`, primitive return/field type, etc.)
    /// to its owning documented declaration, matching IDEA's
    /// `JavaDocumentationProvider.getDocumentedElementOfKeyword`.
    pub fn documented_at(
        &self,
        project: &Project,
        path: &str,
        line: usize,
        column: usize,
    ) -> Result<Option<Definition>> {
        let Ok(file) = self.file(path) else {
            return Ok(None);
        };
        let source = &self.files[file as usize];
        if source.unit.lang != Lang::Java {
            return Ok(None);
        }
        let text = source.checked_text(project)?;
        let lines = rivo_core::Lines::new(&text);
        let Ok(byte) = lines.offset(rivo_core::Position { line, column }) else {
            return Ok(None);
        };
        // Cursor inside a declaration's attached Javadoc comment resolves to that declaration.
        for (index, sym) in source.unit.symbols.iter().enumerate() {
            if sym.kind == Kind::Local || sym.is_anonymous() {
                continue;
            }
            let start = sym.extent.start as usize;
            if byte < start
                && rivo_syntax::javadoc::attached_range(
                    &source.unit,
                    &text,
                    start,
                    self.release(file),
                )
                .is_some_and(|range| range.contains(&byte))
            {
                return Ok(Some(Definition::from(SymbolId {
                    file,
                    local: index as u32,
                })));
            }
        }
        let Some((tok_start, tok_end)) = word_at(&text, byte) else {
            return Ok(None);
        };
        if !is_java_decl_keyword(&text[tok_start..tok_end]) {
            return Ok(None);
        }
        let mut best: Option<(u32, usize)> = None;
        for (index, sym) in source.unit.symbols.iter().enumerate() {
            if sym.kind == Kind::Local || sym.is_anonymous() {
                continue;
            }
            let start = sym.extent.start as usize;
            let end = sym.extent.end as usize;
            if tok_start < start || tok_end > end {
                continue;
            }
            let header_end = declaration_header_end(&text, sym.at.end as usize, end);
            if tok_end > header_end {
                continue;
            }
            // Skip keywords inside annotation arguments or method parameter lists.
            if inside_parens(&text[start..header_end], tok_start - start) {
                continue;
            }
            let span_len = sym.extent.end.saturating_sub(sym.extent.start);
            if best.is_none_or(|(best_len, _)| span_len < best_len) {
                best = Some((span_len, index));
            }
        }
        Ok(best.map(|(_, index)| {
            Definition::from(SymbolId {
                file,
                local: index as u32,
            })
        }))
    }

    pub fn package_info(
        &self,
        project: &Project,
        path: &str,
        line: usize,
        column: usize,
        budget: &Budget,
    ) -> Result<Option<Value>> {
        let Ok(file) = self.file(path) else {
            return Ok(None);
        };
        let package = &self.unit(file).package;
        if package.is_empty() {
            return Ok(None);
        }
        let source = self.files[file as usize].checked_text(project)?;
        let Some(raw) = source.lines().nth(line.saturating_sub(1)) else {
            return Ok(None);
        };
        let Some(tail) = raw
            .trim_start()
            .strip_prefix("package")
            .filter(|s| s.starts_with(char::is_whitespace))
            .map(str::trim_start)
            .filter(|s| s.starts_with(package))
        else {
            return Ok(None);
        };
        let start = raw.len() - tail.len();
        let first = raw[..start].encode_utf16().count() + 1;
        if !(first..=first + package.encode_utf16().count()).contains(&column) {
            return Ok(None);
        }
        let mut classes = BTreeSet::new();
        for file in &self.files {
            budget.check()?;
            if &file.unit.package != package {
                continue;
            }
            for ty in file
                .unit
                .symbols
                .iter()
                .filter(|item| item.kind.is_type() && item.owner.is_none())
            {
                classes.insert(ty.name.as_str());
                ensure!(classes.len() <= 4096, "Package has too many classes");
            }
        }
        let mut text = format!("\u{60}{package}\u{60}\n### Package classes:");
        for name in classes {
            text.push_str(&format!(
                "\n{NBSP}{}",
                code_link(name, &format!("{package}.{name}"))
            ));
            ensure!(text.len() <= 1_048_576, "Documentation exceeds 1 MiB");
        }
        Ok(Some(json!({"documentation":text})))
    }
}

impl Doc<'_> {
    fn render(&self, parameter: Option<u32>) -> Result<String> {
        let symbol = self.db.symbol(self.id);
        let unit = self.db.unit(self.id.file);
        let comment = self.comment()?;
        if let Some(n) = parameter {
            let p = &symbol.params[n as usize];
            let mut text = String::new();
            self.write_annotations(&mut text, unit.parameter_annotations(p), true);
            text.push_str(&format!("{} {}", self.declared_type(p.at, &p.ty)?, p.name));
            if let Some(section) = comment.parameter(&p.name, self)? {
                text.push('\n');
                text.push_str(&section);
            }
            return Ok(text);
        }
        let mut text = String::new();
        if symbol.kind != Kind::Local {
            if let Some(owner) = self
                .db
                .owner_type(self.id)
                .filter(|_| !symbol.kind.is_type())
            {
                let owner_sym = self.db.symbol(owner);
                if !owner_sym.is_anonymous() {
                    let fqn = self.db.fqn(owner);
                    if !fqn.is_empty() {
                        if owner_sym.type_params.is_empty() {
                            text.push_str(&code_link(&fqn, &fqn));
                        } else {
                            let tp_str = self.format_type_params(owner_sym, true)?;
                            if tp_str.contains(" extends ") {
                                text.push_str(&format!("[\u{60}{fqn}{tp_str}\u{60}]()"));
                            } else {
                                let label = format!("{fqn}<{}>", owner_sym.type_params.join(", "));
                                text.push_str(&code_link(&label, &fqn));
                            }
                        }
                        text.push('\n');
                    }
                }
            } else if !unit.package.is_empty() {
                text.push_str(&code_link(&unit.package, &unit.package));
                text.push('\n');
            }
        }
        let flags = modifiers(symbol);
        if symbol.kind.is_type() {
            self.write_annotations(&mut text, &symbol.annotations, true);
            if !flags.is_empty() {
                text.push_str(&flags);
                text.push(' ');
            }
            let kind = match symbol.kind {
                Kind::Interface => "interface",
                Kind::Enum => "enum",
                Kind::Record => "record",
                Kind::Annotation => "@interface",
                _ => "class",
            };
            let name = if self.db.owner_type(self.id).is_some() {
                self.short_name(&self.db.fqn(self.id))
            } else {
                symbol.name.clone()
            };
            text.push_str(&format!("{kind} {name}"));
            if !symbol.type_params.is_empty() {
                text.push_str(&self.format_type_params(symbol, false)?);
            }
            let mut extends = vec![];
            let mut implements = vec![];
            // PsiClassImplUtil provides these supertypes even when the
            // source has no extends clause. The provider omits Enum<E>.
            match symbol.kind {
                Kind::Record => extends.push(self.ty("java.lang.Record")),
                Kind::Annotation => extends.push(self.ty("java.lang.annotation.Annotation")),
                _ => {}
            }
            let permits = self.explicit_permits(symbol)?;
            for parent in &symbol.parents {
                let fqn = self.resolver.type_name(self.id, parent);
                let is_interface = self
                    .db
                    .types_named(&fqn)
                    .iter()
                    .any(|&id| self.db.symbol(id).kind == Kind::Interface);
                let head = &self.text[symbol.at.end as usize..symbol.extent.end as usize];
                let declared = head.split('{').next().unwrap_or_default();
                if symbol.kind != Kind::Interface
                    && (is_interface
                        || declared
                            .split_once("implements")
                            .is_some_and(|(_, rest)| rest.contains(parent)))
                {
                    implements.push(self.ty(parent));
                } else {
                    extends.push(self.ty(parent));
                }
            }
            for (name, parents) in [
                ("extends", extends),
                ("implements", implements),
                ("permits", permits),
            ] {
                if !parents.is_empty() {
                    let sep = if parents.len() <= 3 {
                        format!(",{NBSP}")
                    } else {
                        let pad: String = std::iter::repeat_n(NBSP, name.len() + 1).collect();
                        format!(",\n{pad}")
                    };
                    text.push_str(&format!("\n{name} {}", parents.join(&sep)));
                }
            }
        } else if symbol.kind.callable() {
            self.write_at(
                &mut text,
                &symbol.annotations,
                true,
                AnnotationSite::Declaration,
            );
            let inferred_info = self.infer_method()?;
            match (&inferred_info.contract, inferred_info.pure) {
                (Some(contract), true) => {
                    let args = format!("(value = \"{contract}\",{NBSP}pure = true)");
                    text.push_str(&format!(
                        "{}{NBSP}\n",
                        self.inferred_ann(
                            "org.jetbrains.annotations.Contract",
                            "Contract",
                            Some(&args)
                        )
                    ));
                }
                (Some(contract), false) => {
                    let args = format!("(\"{contract}\")");
                    text.push_str(&format!(
                        "{}{NBSP}\n",
                        self.inferred_ann(
                            "org.jetbrains.annotations.Contract",
                            "Contract",
                            Some(&args)
                        )
                    ));
                }
                (None, true) => {
                    text.push_str(&format!(
                        "{}{NBSP}\n",
                        self.inferred_ann(
                            "org.jetbrains.annotations.Contract",
                            "Contract",
                            Some("(pure = true)")
                        )
                    ));
                }
                (None, false) => {}
            }
            if inferred_info.return_not_null {
                text.push_str(&format!(
                    "{}{NBSP}\n",
                    self.inferred_ann("org.jetbrains.annotations.NotNull", "NotNull", None)
                ));
            } else if inferred_info.return_nullable {
                text.push_str(&format!(
                    "{}{NBSP}\n",
                    self.inferred_ann("org.jetbrains.annotations.Nullable", "Nullable", None)
                ));
            }
            if !flags.is_empty() {
                text.push_str(&flags);
                text.push(NBSP);
            }
            if !symbol.type_params.is_empty() {
                text.push_str(&self.format_type_params(symbol, false)?);
                text.push(NBSP);
            }
            if !symbol.ty.is_empty() {
                self.write_at(&mut text, &symbol.annotations, false, AnnotationSite::Type);
                text.push_str(&self.declared_type(symbol.at, &symbol.ty)?);
                text.push(NBSP);
            }
            text.push_str(&symbol.name);
            text.push('(');
            let indent = if symbol.params.is_empty() {
                String::new()
            } else {
                " ".repeat(self.indent()?)
            };
            for (n, p) in symbol.params.iter().enumerate() {
                if n > 0 {
                    text.push(',');
                }
                text.push('\n');
                text.push_str(&indent);
                self.write_annotations(&mut text, unit.parameter_annotations(p), false);
                if inferred_info
                    .not_null_params
                    .get(n)
                    .copied()
                    .unwrap_or(false)
                {
                    text.push_str(&self.inferred_ann(
                        "org.jetbrains.annotations.NotNull",
                        "NotNull",
                        None,
                    ));
                    text.push(NBSP);
                }
                text.push_str(&self.declared_type(p.at, &p.ty)?);
                text.push(NBSP);
                text.push_str(&p.name);
            }
            if !symbol.params.is_empty() {
                text.push('\n');
            }
            text.push(')');
            let thrown = unit.declared_exceptions(self.id.local);
            if !thrown.is_empty() {
                text.push_str(&format!("\nthrows{NBSP}"));
                let rendered: Vec<String> = thrown.iter().map(|ex| self.ty(ex)).collect();
                text.push_str(&rendered.join(&format!(",{NBSP}")));
            }
        } else {
            self.write_annotations(&mut text, &symbol.annotations, true);
            if !flags.is_empty() {
                text.push_str(&flags);
                text.push(' ');
            }
            if !symbol.ty.is_empty() {
                text.push_str(&self.ty(&symbol.ty));
                text.push(' ');
            }
            text.push_str(&symbol.name);
            if let Some(init) = self.initializer()? {
                text.push_str(" = ");
                text.push_str(&init);
            }
        }
        text.push_str(&comment.render(self)?);
        Ok(text)
    }

    fn inferred_ann(&self, fqn: &str, simple: &str, args: Option<&str>) -> String {
        let head = if (self.in_file_scope)(fqn) {
            type_link(simple, fqn)
        } else {
            simple.to_owned()
        };
        inferred(&format!("{head}{}", args.unwrap_or("")))
    }

    fn write_annotations(&self, out: &mut String, annotations: &[Annotation], split_lines: bool) {
        self.write_at(out, annotations, split_lines, AnnotationSite::All)
    }

    fn write_at(
        &self,
        out: &mut String,
        annotations: &[Annotation],
        split_lines: bool,
        site: AnnotationSite,
    ) {
        let mut shown = HashSet::new();
        for ann in annotations {
            let fqn = self.target(self.id, &ann.name);
            let style = fqn
                .as_deref()
                .and_then(|name| {
                    if let [one] = self.db.types_named(name) {
                        Some(AnnotationStyle::source(self.db.symbol(*one)))
                    } else {
                        (self.annotation_style)(name)
                    }
                })
                .unwrap_or_else(|| AnnotationStyle {
                    documented: !matches!(
                        ann.name.as_str(),
                        "Override" | "SuppressWarnings" | "org.intellij.lang.annotations.Flow"
                    ),
                    ..Default::default()
                });
            if !style.documented || !site.shows(style.type_use) {
                continue;
            }
            let key = fqn.as_deref().unwrap_or(ann.name.as_str()).to_owned();
            if !style.repeatable && !shown.insert(key) {
                continue;
            }
            let simple = ann.name.rsplit('.').next().unwrap_or(&ann.name);
            out.push('@');
            match &fqn {
                Some(target) => out.push_str(&type_link(simple, target)),
                None => out.push_str(simple),
            }
            let args = ann.args.trim();
            if !args.is_empty() {
                out.push('(');
                out.push_str(&self.format_annotation_args(args));
                out.push(')');
            }
            out.push(NBSP);
            if split_lines {
                out.push('\n');
            }
        }
    }

    fn format_annotation_args(&self, args: &str) -> String {
        let parts = split_top_level(args, ',');
        let formatted: Vec<String> = parts
            .into_iter()
            .map(|part| {
                let part = part.trim();
                if let Some((k, v)) = split_key_value(part) {
                    format!("{} = {}", k.trim(), self.format_annotation_value(v.trim()))
                } else {
                    self.format_annotation_value(part)
                }
            })
            .collect();
        formatted.join(&format!(",{NBSP}"))
    }

    fn format_annotation_value(&self, val: &str) -> String {
        if let Some(inner) = val.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            let items: Vec<String> = split_top_level(inner, ',')
                .into_iter()
                .map(|item| self.format_annotation_value(item.trim()))
                .filter(|s| !s.is_empty())
                .collect();
            return format!("{{{}}}", items.join(","));
        }
        // Link qualified constant references like `RequestMethod.GET` or `ElementType.METHOD`.
        if !val.starts_with('"')
            && !val.starts_with('\'')
            && !val.ends_with(".class")
            && val
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'))
            && let Some((ty, field)) = val.rsplit_once('.')
            && let Some(fqn) = self.target(self.id, ty)
        {
            let short_ty = ty.rsplit('.').next().unwrap_or(ty);
            return type_link(&format!("{short_ty}.{field}"), &format!("{fqn}#{field}"));
        }
        val.to_owned()
    }
}

fn word_at(text: &str, byte: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if byte >= bytes.len() {
        return None;
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    if !is_word(bytes[byte]) {
        return None;
    }
    let mut start = byte;
    while start > 0 && is_word(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = byte + 1;
    while end < bytes.len() && is_word(bytes[end]) {
        end += 1;
    }
    Some((start, end))
}

fn is_java_decl_keyword(word: &str) -> bool {
    matches!(
        word,
        "class"
            | "interface"
            | "enum"
            | "record"
            | "public"
            | "protected"
            | "private"
            | "static"
            | "final"
            | "abstract"
            | "default"
            | "synchronized"
            | "native"
            | "strictfp"
            | "transient"
            | "volatile"
            | "sealed"
            | "non-sealed"
            | "extends"
            | "implements"
            | "permits"
            | "throws"
            | "void"
            | "boolean"
            | "byte"
            | "short"
            | "int"
            | "long"
            | "char"
            | "float"
            | "double"
    )
}

fn declaration_header_end(text: &str, after_name: usize, limit: usize) -> usize {
    let slice = &text[after_name.min(limit)..limit];
    let mut paren = 0usize;
    let mut in_str: Option<u8> = None;
    let mut escaped = false;
    for (i, &b) in slice.as_bytes().iter().enumerate() {
        if let Some(q) = in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                in_str = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => in_str = Some(b),
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'{' | b';' | b'=' if paren == 0 => return after_name + i,
            _ => {}
        }
    }
    limit
}

fn inside_parens(header: &str, pos: usize) -> bool {
    let mut paren = 0usize;
    let mut in_str: Option<u8> = None;
    let mut escaped = false;
    for &b in header.as_bytes().iter().take(pos) {
        if let Some(q) = in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                in_str = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => in_str = Some(b),
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            _ => {}
        }
    }
    paren > 0
}

fn split_top_level(input: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut in_str: Option<char> = None;
    let mut escaped = false;
    for (i, ch) in input.char_indices() {
        if let Some(q) = in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_str = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_str = Some(ch),
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth = depth.saturating_sub(1),
            c if c == sep && depth == 0 => {
                out.push(&input[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&input[start..]);
    out
}

fn split_key_value(part: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    let mut in_str: Option<char> = None;
    let mut escaped = false;
    for (i, ch) in part.char_indices() {
        if let Some(q) = in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_str = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_str = Some(ch),
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth = depth.saturating_sub(1),
            '=' if depth == 0 => {
                let key = part[..i].trim();
                if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    return Some((key, &part[i + 1..]));
                }
                return None;
            }
            _ => {}
        }
    }
    None
}

/// Resolve `indent_size` for a Java file from `.editorconfig` files within the
/// project, matching IDEA's `CodeStyle.getIndentSize(file)` (default 4).
fn editorconfig_indent(project: &Project, path: &str) -> Option<usize> {
    let mut dir = Path::new(path).parent();
    for _ in 0..32 {
        let rel = match dir {
            Some(d) if !d.as_os_str().is_empty() => d.join(".editorconfig"),
            _ => Path::new(".editorconfig").to_path_buf(),
        };
        if let Ok(Some(content)) = project.snapshot(&rel) {
            let (indent, is_root) = parse_editorconfig_java_indent(&content);
            if let Some(size) = indent {
                return Some(size);
            }
            if is_root {
                break;
            }
        }
        match dir.and_then(Path::parent) {
            Some(parent) if dir != Some(parent) => dir = Some(parent),
            _ => break,
        }
    }
    None
}

fn parse_editorconfig_java_indent(content: &str) -> (Option<usize>, bool) {
    let mut is_root = false;
    let mut in_preamble = true;
    let mut section_matches = false;
    let mut indent = None;
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(glob) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            in_preamble = false;
            section_matches = editorconfig_section_matches_java(glob.trim());
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim().to_ascii_lowercase();
        if in_preamble && key == "root" && val == "true" {
            is_root = true;
        } else if section_matches
            && key == "indent_size"
            && let Ok(n) = val.parse::<usize>()
            && (1..=16).contains(&n)
        {
            indent = Some(n);
        }
    }
    (indent, is_root)
}

fn editorconfig_section_matches_java(section: &str) -> bool {
    if section == "*" || section == "**" || section == "*.java" || section.ends_with("/*.java") {
        return true;
    }
    if let Some(inner) = section
        .strip_prefix("*.{")
        .and_then(|s| s.strip_suffix('}'))
    {
        return inner.split(',').any(|ext| ext.trim() == "java");
    }
    false
}
