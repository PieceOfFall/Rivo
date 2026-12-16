//! Project a class and its named member classes onto one virtual Java
//! document, in classfile table order. Retain only the requested declaration,
//! its annotation prefix and one line of following context.
use super::{
    Attributes, Class, Index, Member, Parsed, declarations, documentation, type_use,
    types::generics,
};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use serde_json::{Value, json};

fn class_line(class: &Class) -> String {
    let mut header = format!("{} {}", class.prefix(), class.simple());
    if !class.parameters.is_empty() {
        header += " ";
        header += &generics(&class.parameters, &class.bounds, str::to_owned);
    }
    header += &class.inherits(" ", str::to_owned);
    header + " {"
}

fn member_line(class: &Class, member: &Member<'_>) -> String {
    let decl = &member.decl;
    let sym = &decl.symbol;
    let mut parts = vec![
        member.prefix(class),
        generics(&sym.type_params, &decl.bounds, str::to_owned),
        type_use::render(&member.attrs, None, &sym.ty),
        sym.name.clone(),
    ];
    parts.retain(|v| !v.is_empty());
    let mut text = parts.join(" ");
    if member.field() {
        if let Some(v) = &member.constant {
            text.push_str(" = ");
            text.push_str(v);
        }
        return text + ";";
    }
    text.push('(');
    text += &sym
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            format!(
                "{} {}",
                type_use::render(&member.attrs, Some(i as u8), &p.ty),
                p.name
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    text.push(')');
    if !decl.throws.is_empty() {
        text += " throws ";
        text += &decl.throws.join(", ");
    }
    text + if member.flags & (0x400 | 0x100) != 0 {
        ";"
    } else {
        " { /* compiled code */ }"
    }
}

struct Layout<'a> {
    index: &'a Index,
    budget: &'a Budget,
    target: &'a str,
    local: u32,
    root: usize,
    classes: usize,
    bytes: u64,
    symbols: usize,
    line: usize,
    found: usize,
    snippet: Vec<String>,
    name: String,
    doc: String,
}

impl Layout<'_> {
    fn record(&mut self, depth: usize, selected: bool, line: impl FnOnce() -> String) {
        if selected {
            self.found = self.line;
        }
        if self.found > 0 && self.snippet.len() < 2 {
            let text = line();
            self.snippet.push(if text.is_empty() {
                text
            } else {
                "    ".repeat(depth) + &text
            });
        }
        self.line += 1;
    }

    fn declaration(
        &mut self,
        depth: usize,
        selected: bool,
        attrs: &Attributes<'_>,
        line: impl FnOnce() -> String,
    ) {
        if !selected && (self.found == 0 || self.snippet.len() == 2) {
            self.line += 1 + 3 * usize::from(attrs.deprecated) + attrs.declarations(None).count();
            return;
        }
        let prefix = std::iter::once("/**")
            .chain([" * @deprecated", " */"])
            .take(if attrs.deprecated { 3 } else { 0 })
            .map(str::to_string)
            .chain(attrs.declarations(None).map(|a| a.java()));
        if selected {
            let mut lines: Vec<_> = prefix.collect();
            self.line += lines.len();
            lines.push(line());
            self.record(depth, true, || {
                lines.join(&format!("\n{}", "    ".repeat(depth)))
            });
        } else {
            for text in prefix {
                self.record(depth, false, || text);
            }
            self.record(depth, false, line);
        }
    }

    fn visit(&mut self, name: &str, flags: Option<usize>, depth: usize) -> Result<()> {
        self.budget.check()?;
        ensure!(
            self.classes < declarations::MAX_CLASSES && depth <= 32,
            "Class view exceeds nesting limit"
        );
        let Some(loc) = self.index.locate(&name.replace(['/', '$'], ".")) else {
            return Ok(());
        };
        if loc.root != self.root || loc.entry.strip_suffix(".class") != Some(name) {
            return Ok(());
        }
        let data = self.index.archives.content(&loc, self.budget)?;
        self.classes += 1;
        self.bytes += data.len() as u64;
        ensure!(
            data.len() <= 2 << 20 && self.bytes <= declarations::MAX_BYTES,
            "Class view exceeds byte limit"
        );
        let parsed = Parsed::read(name, &data, flags, self.budget)?;
        let class = &parsed.class;
        self.symbols += parsed.members.len() + 1;
        ensure!(
            self.symbols <= declarations::MAX_SYMBOLS,
            "Class view exceeds member limit"
        );
        let target = name == self.target;
        let selected = parsed.members.iter().find(|m| m.local == Some(self.local));
        let header = target && (self.local == 0 || selected.is_some_and(Member::constructor));
        if target && (header || selected.is_some()) {
            self.name =
                selected.map_or_else(|| class.simple().to_owned(), |s| s.decl.symbol.name.clone());
            self.doc = documentation::render(&parsed, selected, self.index, self.budget)?;
            ensure!(self.doc.len() <= 1_048_576, "Documentation exceeds 1 MiB");
        }
        self.declaration(depth, header, &parsed.attrs, || class_line(class));
        let mut prev_field = None;
        for m in &parsed.members {
            if prev_field.is_some_and(|field: bool| !(field && m.field())) {
                self.record(0, false, String::new);
            }
            if self.snippet.len() == 2 {
                return Ok(());
            }
            self.declaration(
                depth + 1,
                target && !header && m.local == Some(self.local),
                &m.attrs,
                || member_line(class, m),
            );
            prev_field = Some(m.field());
            if self.snippet.len() == 2 {
                return Ok(());
            }
        }
        for &(inner, flags) in &parsed.details.inner {
            if prev_field.is_some() {
                self.record(0, false, String::new);
            }
            if self.snippet.len() == 2 {
                return Ok(());
            }
            self.visit(inner, Some(flags), depth + 1)?;
            prev_field = Some(false);
            if self.snippet.len() == 2 {
                return Ok(());
            }
        }
        self.record(depth, false, || "}".into());
        Ok(())
    }
}

pub(super) fn report(
    index: &Index,
    internal: &str,
    local: u32,
    project: &Project,
    budget: &Budget,
) -> Result<Option<Value>> {
    let outer = internal.split('$').next().unwrap_or(internal);
    let Some(loc) = index.locate(&outer.replace('/', ".")) else {
        return Ok(None);
    };
    let mut view = Layout {
        index,
        budget,
        target: internal,
        local,
        root: loc.root,
        classes: 0,
        bytes: 0,
        symbols: 0,
        line: if outer.contains('/') { 7 } else { 5 },
        found: 0,
        snippet: Vec::new(),
        name: String::new(),
        doc: String::new(),
    };
    view.visit(outer, None, 0)?;
    if view.snippet.len() != 2 {
        return Ok(None);
    }
    let path = declarations::relative(project.root(), &index.archives.roots[loc.root].path);
    Ok(Some(json!({
        "symbolInfo": {
            "name": view.name, "language": "Java", "declarationLine":view.found,
            "declarationFile":format!("{path}!/{}",loc.entry),
            "declarationText":format!("<…>\n{}\n<…>", view.snippet.join("\n")),
        },
        "documentation": view.doc
    })))
}
