//! The common (type/field) and method sections have different orders in
//! JavaDocInfoGenerator. Each cell is rendered in the context of its tag.
use super::{Comment, CopiedFrom, Doc, code_link, format_see_tag, markup};
use anyhow::{Result, ensure};
use std::{collections::BTreeSet, fmt::Write};

const API: [(&str, &str); 3] = [
    ("apiNote", "API Note:"),
    ("implSpec", "Implementation\nRequirements:"),
    ("implNote", "Implementation\nNote:"),
];

#[derive(Default)]
struct Sections(String);

impl Sections {
    fn row(&mut self, heading: &str, cell: &str) -> Result<()> {
        let first = self.0.is_empty();
        if first {
            self.0.push('\n');
        }
        write!(self.0, "\n| \n{heading}\n | {cell} |")?;
        if first {
            self.0.push_str("\n| --- | --- |");
        }
        ensure!(self.0.len() <= 1_048_576, "Javadoc sections exceed 1 MiB");
        Ok(())
    }

    fn paragraph(&mut self, heading: &str, content: &str) -> Result<()> {
        let end = if content.is_empty() || content.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        self.row(heading, &format!("\n{content}{end}"))
    }

    fn multiple(&mut self, heading: &str, tags: &[String], d: &Doc<'_>) -> Result<()> {
        if !tags.is_empty() {
            self.row(
                heading,
                &markup::paragraph(tags.iter().map(String::as_str), d)?,
            )?;
        }
        Ok(())
    }
}

impl Comment {
    pub(in super::super) fn parameter(&self, name: &str, d: &Doc<'_>) -> Result<Option<String>> {
        let Some(value) = self.params.get(name) else {
            return Ok(None);
        };
        Ok(Some(markup::parameter(name, value, d)?))
    }

    fn parameters(&self, rows: &mut Sections, d: &Doc<'_>) -> Result<()> {
        let symbol = d.db.symbol(d.id);
        let mut params = Vec::new();
        for p in &symbol.params {
            if let Some(value) = self.parameter(&p.name, d)? {
                params.push(value);
            }
        }
        if !params.is_empty() {
            rows.row("Params:", &params.join("\n"))?;
        }
        let mut types = Vec::new();
        for tp in &symbol.type_params {
            if let Some(value) = self.parameter(&format!("<{tp}>"), d)? {
                types.push(value);
            }
        }
        if !types.is_empty() {
            rows.row("Type parameters:", &types.join("\n"))?;
        }
        Ok(())
    }

    fn exceptions(&self, rows: &mut Sections, d: &Doc<'_>) -> Result<()> {
        let mut lines = Vec::new();
        let mut documented = BTreeSet::new();
        for (ex, desc) in &self.throws {
            if ex.is_empty() {
                continue;
            }
            let fqn = d.target(d.id, ex);
            let simple = ex.rsplit('.').next().unwrap_or(ex);
            let link = match &fqn {
                Some(target) => code_link(simple, target),
                None => format!("`{simple}`"),
            };
            documented.insert(fqn.unwrap_or_else(|| ex.clone()));
            let desc = markup::render(desc, d)?;
            lines.push(if desc.is_empty() {
                link
            } else {
                format!("{link} – {desc}")
            });
        }
        for ex in d.db.unit(d.id.file).declared_exceptions(d.id.local) {
            let fqn = d.target(d.id, ex);
            let key = fqn.as_deref().unwrap_or(ex.as_str());
            if documented.contains(key) || documented.contains(ex.as_str()) {
                continue;
            }
            let simple = ex.rsplit('.').next().unwrap_or(ex);
            lines.push(match &fqn {
                Some(target) => code_link(simple, target),
                None => format!("`{simple}`"),
            });
        }
        if !lines.is_empty() {
            rows.paragraph("Throws:", &lines.join("\n"))?;
        }
        Ok(())
    }

    fn api(&self, rows: &mut Sections, d: &Doc<'_>) -> Result<()> {
        for (key, heading) in API {
            if let Some((_, value)) = self.other.iter().find(|(name, _)| name == key) {
                rows.row(heading, &markup::paragraph([value.as_str()], d)?)?;
            }
        }
        Ok(())
    }

    fn see_also(&self, rows: &mut Sections, d: &Doc<'_>) -> Result<()> {
        if !self.see.is_empty() {
            let values = self
                .see
                .iter()
                .map(|s| format_see_tag(s.trim(), d))
                .collect::<Result<Vec<_>>>()?;
            rows.paragraph("See Also:", &values.join(",\n"))?;
        }
        Ok(())
    }

    pub(in super::super) fn render(&self, d: &Doc<'_>) -> Result<String> {
        let mut rows = Sections::default();
        let callable = d.db.symbol(d.id).kind.callable();
        if let Some((kind, simple, fqn, desc)) = &self.copied_from {
            let heading = match kind {
                CopiedFrom::Interface => "From interface:",
                CopiedFrom::Class => "From class:",
                CopiedFrom::Field => "From field:",
            };
            let formatted = markup::render(desc, d)?;
            rows.paragraph(heading, &format!("{}\n{formatted}", code_link(simple, fqn)))?;
        }
        if callable {
            if !self.bases.is_empty() {
                rows.paragraph("Specified by:", &self.bases.join("\n"))?;
            }
            if !self.overrides.is_empty() {
                rows.paragraph("Overrides:", &self.overrides.join("\n"))?;
            }
        } else {
            self.api(&mut rows, d)?;
        }
        if let Some(value) = &self.deprecated {
            rows.row("Deprecated", &markup::paragraph([value.as_str()], d)?)?;
        }
        if callable {
            self.parameters(&mut rows, d)?;
            if self.has_return_tag || !self.returns.is_empty() {
                rows.row("Returns:", &markup::paragraph([self.returns.as_str()], d)?)?;
            }
            self.exceptions(&mut rows, d)?;
        }
        rows.multiple("Since:", &self.since, d)?;
        if !callable {
            self.see_also(&mut rows, d)?;
        }
        if let Some(value) = &self.version {
            rows.row("Version:", &markup::paragraph([value.as_str()], d)?)?;
        }
        rows.multiple("Author:", &self.authors, d)?;
        if callable {
            self.api(&mut rows, d)?;
            self.see_also(&mut rows, d)?;
        } else {
            self.parameters(&mut rows, d)?;
        }
        for (name, value) in &self.other {
            if API.iter().any(|(key, _)| key == name)
                || matches!(name.as_str(), "serial" | "serialData" | "serialField")
            {
                continue;
            }
            rows.row(name, &markup::paragraph([value.as_str()], d)?)?;
        }

        let mut text = String::new();
        let body = markup::render(&self.text, d)?;
        // The converter trims only the entire document. Preserve newlines
        // emitted by block tags, including those before a quote or a table.
        let body = body.trim_start_matches([' ', '\t']);
        let body = if rows.0.is_empty() {
            body.trim_end()
        } else {
            body
        };
        if !body.is_empty() {
            text.push('\n');
            text.push_str(body);
        }
        // TABLE first ensures the previous line ended, then appends a
        // newline unconditionally. Skip only that conditional first line
        // from Sections::row when the body already ended in a line break.
        let table = if text.ends_with('\n') {
            rows.0.strip_prefix('\n').unwrap_or(&rows.0)
        } else {
            &rows.0
        };
        text.push_str(table);
        Ok(text)
    }
}
