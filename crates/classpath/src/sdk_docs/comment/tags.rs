use super::Doc;
use anyhow::{Result, ensure};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Comment<'a> {
    pub body: String,
    tags: Vec<(&'a str, String)>,
}

fn split(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace)
        .map_or((text, ""), |(k, rest)| (k, rest.trim_start()))
}

impl<'a> Comment<'a> {
    pub fn parse(text: &'a str) -> Result<Self> {
        let mut out = Self::default();
        let mut pre = false;
        for line in text.lines() {
            let content = line.trim();
            if !pre && let Some(tag) = content.strip_prefix('@') {
                let (name, value) = split(tag);
                ensure!(out.tags.len() < 1024, "SDK comment has too many tags");
                out.tags.push((name, value.into()));
            } else {
                let dest = out.tags.last_mut().map_or(&mut out.body, |(_, v)| v);
                if !dest.is_empty() {
                    dest.push('\n');
                }
                dest.push_str(line);
            }
            if line.contains("<pre>") {
                pre = true
            }
            if line.contains("</pre>") {
                pre = false
            }
        }
        Ok(out)
    }
}

impl Doc<'_> {
    // Inherit a type parameter description only when a direct API parent
    // receives the exact variable. A List<E> documents its E, a List<Foo<E>>
    // does not describe the child's E.
    fn inherited_params(&self) -> Result<Vec<String>> {
        use rivo_java_se::generics;
        let Some(class) = generics::class_for_inheritance(&self.target.owner, self.release) else {
            return Ok(vec![]);
        };
        let mut found = HashMap::new();
        for parent in class
            .parents
            .iter()
            .filter(|p| !p.arguments.is_empty())
            .take(16)
        {
            self.budget.check()?;
            if !parent
                .arguments
                .iter()
                .any(|t| t.variable && t.dimensions == 0)
            {
                continue;
            }
            let Some(base) = generics::class_for_inheritance(&parent.name, self.release) else {
                continue;
            };
            let parent_target = super::super::target::Target {
                owner: parent.name.clone(),
                member: super::super::target::Item::Type,
            };
            let Some(doc) = self.sdk.read(parent_target.top_level(), self.budget)? else {
                continue;
            };
            let Some(id) = parent_target.local(&doc.unit) else {
                continue;
            };
            let start = doc.unit.symbols[id as usize].extent.start as usize;
            let Some(raw) = rivo_syntax::javadoc::attached(
                &doc.unit,
                &doc.text,
                start,
                self.release
            ) else {
                continue;
            };
            ensure!(raw.len() <= 262144, "SDK comment exceeds 256 KiB");
            let tags = Comment::parse(&raw)?;
            for (actual, formal) in parent.arguments.iter().zip(&base.parameters) {
                if !actual.variable || actual.dimensions != 0 || found.contains_key(&actual.name) {
                    continue;
                }
                let param = format!("<{}>", formal.name);
                if let Some(description) = tags
                    .tags
                    .iter()
                    .filter(|(tag, _)| *tag == "param")
                    .map(|(_, v)| split(v))
                    .find_map(|(key, rest)| (key == param).then_some(rest))
                {
                    let value = self.body(description)?;
                    found.insert(
                        actual.name.clone(),
                        format!("\u{60}<{}>\u{60} – {value}", actual.name),
                    );
                }
            }
            if found.len() >= class.parameters.len() {
                break;
            }
        }
        Ok(self
            .class()
            .type_params
            .iter()
            .filter_map(|name| found.remove(name.as_str()))
            .collect())
    }

    pub(super) fn sections(&self, comment: &Comment<'_>) -> Result<Vec<(&'static str, String)>> {
        let mut grouped: HashMap<&'static str, Vec<String>> = HashMap::new();
        for (tag, value) in &comment.tags {
            self.budget.check()?;
            let value = value.trim();
            let (label, text) = match *tag {
                "param" => {
                    let (name, detail) = split(value);
                    let title = if name.starts_with('<') {
                        "Type parameters"
                    } else {
                        "Params"
                    };
                    (
                        title,
                        format!("\u{60}{name}\u{60} – {}", self.body(detail)?),
                    )
                }
                "throws" | "exception" => {
                    let (name, detail) = split(value);
                    let ty = self
                        .resolve(name)
                        .map(|fqn| {
                            rivo_java::documentation::code_link(
                                name.rsplit('.').next().unwrap_or(name),
                                &fqn,
                            )
                        })
                        .unwrap_or_else(|| name.to_owned());
                    (
                        "Throws",
                        if detail.is_empty() {
                            ty
                        } else {
                            format!("{ty} – {}", self.body(detail)?)
                        },
                    )
                }
                "return" => ("Returns", self.body(value)?),
                "since" => ("Since", self.body(value)?),
                "author" => ("Author", self.body(value)?),
                "implSpec" => ("Implementation\nRequirements", self.body(value)?),
                "implNote" => ("Implementation\nNote", self.body(value)?),
                "apiNote" => ("API Note", self.body(value)?),
                "deprecated" => ("Deprecated", self.body(value)?),
                "see" => {
                    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
                    (
                        "See Also",
                        if value.starts_with(['<', '"']) {
                            self.body(&value)?
                        } else {
                            self.link(&value, false, false)
                        },
                    )
                }
                _ => continue,
            };
            if !text.is_empty() {
                grouped.entry(label).or_default().push(text);
            }
        }
        let mut order = vec!["Deprecated", "Params"];
        let ty = self.symbol().kind.is_type();
        if ty && !self.symbol().type_params.is_empty() && !grouped.contains_key("Type parameters") {
            let inherited = self.inherited_params()?;
            if !inherited.is_empty() {
                grouped.insert("Type parameters", inherited);
            }
        }
        if !ty {
            order.push("Type parameters");
        }
        order.extend([
            "Returns",
            "Throws",
            "Since",
            "API Note",
            "Implementation\nRequirements",
            "Implementation\nNote",
            "See Also",
            "Author",
        ]);
        if ty {
            order.push("Type parameters");
        }
        let rows = order
            .into_iter()
            .filter_map(|title| {
                let items = grouped.get(title)?;
                let sep = match title {
                    "Author" => ", ",
                    "See Also" => ",\n",
                    _ => "\n",
                };
                Some((title, items.join(sep)))
            })
            .collect();
        Ok(rows)
    }
}
