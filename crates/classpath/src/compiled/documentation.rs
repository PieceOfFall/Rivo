//! Java quick documentation for library declarations without source.
use super::{Class, Index, Member, Parsed, annotations::Visible, inference, types::generics};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::documentation::{NBSP, code_link, inferred, type_link};
use rivo_java_se::descriptor::primitive;

impl Class {
    fn display<'a>(&self, name: &'a str) -> &'a str {
        name.strip_prefix("java.lang.")
            .filter(|rest| rest.starts_with(char::is_uppercase))
            .or_else(|| {
                name.strip_prefix(&self.package)?
                    .strip_prefix('.')
                    .filter(|rest| rest.starts_with(char::is_uppercase))
            })
            .unwrap_or(name)
    }

    fn link(&self, name: &str) -> String {
        let raw = name.trim_end_matches("...");
        if raw.contains('.') {
            type_link(self.display(raw), raw) + &name[raw.len()..]
        } else {
            name.to_owned()
        }
    }

    fn ty(&self, raw: &str) -> String {
        let mut out = String::new();
        let mut start = 0;
        for (i, c) in raw.char_indices() {
            if c.is_alphanumeric() || matches!(c, '_' | '$' | '.') {
                continue;
            }
            if start < i {
                out += &self.link(&raw[start..i]);
            }
            out.push(c);
            start = i + c.len_utf8();
        }
        out + &self.link(&raw[start..])
    }

    fn variables(&self) -> String {
        generics(&self.parameters, &self.bounds, |t| self.ty(t))
    }

    fn class_doc(&self, visible: &Visible<'_>) -> String {
        let mut text = String::new();
        if !self.package.is_empty() {
            text += &code_link(&self.package, &self.package);
            text.push('\n');
        }
        visible.write(&mut text, None);
        text += &format!("{} {}{}", self.prefix(), self.name, self.variables());
        text += &self.inherits("\n", |t| self.ty(t));
        text
    }

    fn owner(&self) -> String {
        let name = self.full_name();
        if self.parameters.is_empty() {
            code_link(&name, &name)
        } else {
            format!("[\u{60}{name}{}\u{60}]()", self.variables())
        }
    }

    fn exception_link(&self, name: &str) -> String {
        let label = name
            .split('.')
            .skip_while(|part| !part.starts_with(char::is_uppercase))
            .collect::<Vec<_>>()
            .join(".");
        code_link(if label.is_empty() { name } else { &label }, name)
    }
}

fn section(doc: &mut String, deprecated: bool, rows: Vec<(String, String)>) {
    let mut first = true;
    for (title, body) in deprecated
        .then_some(("Deprecated".to_owned(), String::new()))
        .into_iter()
        .chain(rows.into_iter().map(|(k, v)| (k + ":", v + "\n")))
    {
        if first {
            doc.push('\n')
        }
        *doc += &format!("\n| \n{title}\n | \n{body} |");
        if first {
            *doc += "\n| --- | --- |";
            first = false;
        }
    }
}

pub(super) fn render(
    parsed: &Parsed<'_>,
    selected: Option<&Member<'_>>,
    index: &Index,
    budget: &Budget,
) -> Result<String> {
    let class = &parsed.class;
    let Some(m) = selected else {
        let visible = Visible::read(&parsed.attrs, index, budget, &Default::default())?;
        let mut doc = class.class_doc(&visible);
        section(&mut doc, parsed.attrs.deprecated, vec![]);
        return Ok(doc);
    };
    let mut doc = class.owner() + "\n";
    let inference = inference::analyze(parsed, m, index, budget)?;
    let visible = Visible::read(&m.attrs, index, budget, &inference)?;
    visible.write(&mut doc, None);
    let sig = &m.decl;
    let s = &sig.symbol;
    for a in [
        (inference.nonnull && visible.show_inferred("org.jetbrains.annotations.NotNull", None))
            .then_some("NotNull"),
        inference
            .contract
            .filter(|_| visible.show_inferred("org.jetbrains.annotations.Contract", None)),
    ]
    .into_iter()
    .flatten()
    {
        doc += &inferred(a);
        doc.push(NBSP);
        doc.push('\n');
    }
    let prefix = m
        .prefix(class)
        .split_whitespace()
        .filter(|word| !matches!(*word, "native" | "synchronized" | "strictfp"))
        .collect::<Vec<_>>()
        .join(" ");
    for part in [
        prefix,
        generics(&s.type_params, &sig.bounds, |t| class.ty(t)),
        class.ty(&s.ty),
    ] {
        if !part.is_empty() {
            doc += &part;
            doc.push(if m.field() { ' ' } else { NBSP });
        }
    }
    doc += &s.name;
    if m.field() {
        if let Some(literal) = &m.constant {
            doc += " = ";
            doc += literal;
        }
        section(&mut doc, m.attrs.deprecated, vec![]);
        return Ok(doc);
    }
    doc.push('(');
    for (i, p) in s.params.iter().enumerate() {
        if i > 0 {
            doc.push(',');
        }
        doc += "\n    ";
        visible.write(&mut doc, Some(i as u8));
        if inference.accepts_null
            && primitive(&p.ty).is_none()
            && visible.show_inferred("org.jetbrains.annotations.Nullable", Some(i as u8))
        {
            doc += &inferred("Nullable");
            doc.push(NBSP);
        }
        doc += &class.ty(&p.ty);
        doc.push(NBSP);
        doc += &p.name;
    }
    if !s.params.is_empty() {
        doc.push('\n');
    }
    doc.push(')');
    if !sig.throws.is_empty() {
        doc += "\nthrows";
        doc.push(NBSP);
        for (i, ty) in sig.throws.iter().enumerate() {
            if i > 0 {
                doc.push(',');
                doc.push(NBSP);
            }
            doc += &if class.parameters.contains(ty) {
                type_link(ty, ty)
            } else {
                class.ty(ty)
            };
        }
    }
    let mut rows = super::inheritance::rows(class, m, index, budget)?;
    if !sig.throws.is_empty() {
        rows.push((
            "Throws".into(),
            sig.throws
                .iter()
                .map(|t| class.exception_link(t))
                .collect::<Vec<_>>()
                .join("\n"),
        ));
    }
    section(&mut doc, m.attrs.deprecated, rows);
    Ok(doc)
}
