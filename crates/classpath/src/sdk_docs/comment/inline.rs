use super::Doc;
use anyhow::{Result, ensure};

pub(super) fn entities(text: &str) -> String {
    let mut text = text.replace("\\u005C", "\\");
    for (entity, value) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&nbsp;", "\u{a0}"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ] {
        if text.contains(entity) {
            text = text.replace(entity, value);
        }
    }
    text
}

/// Extract an inline tag, retaining balanced braces in code examples.
fn take_tag(raw: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    for (i, c) in raw.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => return Some((&raw[..i], &raw[i + 1..])),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn trim_space(text: &mut String) {
    while text.ends_with(' ') {
        text.pop();
    }
}

fn line(text: &mut String) {
    trim_space(text);
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
}

impl Doc<'_> {
    fn anchor(&self, tag: &str) -> String {
        let Some((_, href)) = tag.split_once("href=") else {
            return String::new();
        };
        let href = href
            .trim_start_matches(['\'', '"'])
            .split(['\'', '"', ' '])
            .next()
            .unwrap_or("");
        if let Some(target) = self.href(href) {
            return format!("psi_element://{target}");
        }
        let depth = self.file.unit.package.split('.').count();
        let url = href.replace("{@docRoot}", &vec![".."; depth].join("/"));
        if !url.contains(':') || url.starts_with("https://") || url.starts_with("http://") {
            url
        } else {
            String::new()
        }
    }

    pub(super) fn inline(&self, content: &str, pre: bool) -> Result<String> {
        let compact = content.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut rest = compact.as_str();
        let mut out = String::new();
        let mut code = false;
        let mut anchor = None;
        let mut tags = 0usize;
        while !rest.is_empty() {
            let Some(pos) = rest.find(['<', '{']) else {
                out += rest;
                break;
            };
            out += &rest[..pos];
            rest = &rest[pos..];
            tags += 1;
            ensure!(
                tags <= 8192 && out.len() <= 1 << 20,
                "SDK markup is too large"
            );
            if tags.is_multiple_of(64) {
                self.budget.check()?;
            }
            if let Some(raw) = rest.strip_prefix("{@") {
                let Some((tag, next)) = take_tag(raw) else {
                    out += rest;
                    break;
                };
                let (name, data) = tag.split_once(' ').unwrap_or((tag, ""));
                match name {
                    "code" if !pre && !code => out += &format!("\u{60}{data}\u{60}"),
                    "link" | "linkplain" => {
                        // Markdown does not allow nesting hyperlinks.
                        if let Some(url) = anchor.take() {
                            out += &format!("]({url})");
                        }
                        out += &self.link(data, name == "linkplain", code);
                    }
                    "code" | "literal" => out += data,
                    "docRoot" => {
                        out += &vec![".."; self.file.unit.package.split('.').count()].join("/")
                    }
                    _ => {}
                }
                rest = next;
            } else if let Some(raw) = rest.strip_prefix('<')
                && raw.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!')
                && let Some((tag, next)) = raw.split_once('>')
                && !tag.contains('<')
            {
                let label = tag
                    .trim_end_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                rest = next;
                match label.as_str() {
                    "/ul" | "/ol" => {
                        line(&mut out);
                        out.push('\n');
                        rest = rest.trim_start();
                    }
                    "p" | "/p" | "br" | "ul" | "ol" | "/li" | "div" | "/div" => {
                        line(&mut out);
                        rest = rest.trim_start();
                    }
                    "li" => {
                        line(&mut out);
                        out += "- ";
                        rest = rest.trim_start();
                    }
                    "code" | "/code" => {
                        if !pre {
                            out.push('\u{60}');
                        }
                        code = label == "code";
                    }
                    "i" | "/i" | "em" | "/em" => out.push('_'),
                    "b" | "/b" | "strong" | "/strong" => out += "**",
                    "a" => {
                        anchor = Some(self.anchor(tag));
                        out.push('[');
                        rest = rest.trim_start();
                    }
                    "/a" => {
                        if let Some(target) = anchor.take() {
                            trim_space(&mut out);
                            out += &format!("]({target})");
                        }
                    }
                    _ => {}
                }
            } else {
                out.push(rest.as_bytes()[0] as char);
                rest = &rest[1..];
            }
        }
        Ok(entities(out.trim()))
    }
}
