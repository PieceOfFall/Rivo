use super::{Doc, inline::entities};
use anyhow::Result;

const FENCE: &str = "\u{60}\u{60}\u{60}";

fn remove_indent(raw: &str) -> String {
    let indent = raw
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start_matches(' ').len())
        .min()
        .unwrap_or(0);
    raw.lines()
        .map(|line| line.get(indent..).unwrap_or("").trim_end())
        .collect::<Vec<_>>()
        .join("\n")
}

impl Doc<'_> {
    fn quote(&self, text: &str) -> Result<String> {
        if text.contains("{@code") {
            // Inline code blocks embedded in a quote are rendered as
            // indented preformatted text, with the final hard line break.
            return Ok(format!(">   {}\n  \n", self.inline(text, true)?));
        }
        let mut lines = Vec::new();
        let text = remove_indent(text);
        for line in text.trim_matches('\n').lines() {
            let padding = &line[..line.len() - line.trim_start().len()];
            lines.push(format!("> {padding}{}", self.inline(line, true)?));
        }
        Ok(lines.join("\n") + "\n")
    }

    pub(super) fn body(&self, mut input: &str) -> Result<String> {
        let mut out = String::new();
        let mut first_quote = true;
        while let Some((prefix, after)) = input.split_once("<pre>") {
            let Some((pre, tail)) = after.split_once("</pre>") else {
                break;
            };
            self.budget.check()?;
            let before = prefix.trim_end();
            let quote = before.strip_suffix("<blockquote>");
            let prose = self.inline(quote.unwrap_or(before), false)?;
            if !out.is_empty() && !prose.is_empty() {
                out.push('\n');
            }
            out += &prose;
            if quote.is_some() {
                if !out.is_empty() {
                    out.push('\n');
                }
                if first_quote {
                    first_quote = false;
                    out.push('\n');
                }
                out += &self.quote(pre)?;
                input = tail
                    .trim_start()
                    .strip_prefix("</blockquote>")
                    .unwrap_or(tail);
            } else if let Some(code) = pre
                .trim()
                .strip_prefix("{@code")
                .and_then(|s| s.strip_suffix('}'))
            {
                let code = remove_indent(code.trim_matches('\n'));
                out += &format!("\n{FENCE}\n{}\n{FENCE}", code.trim());
                input = tail;
            } else {
                out += &entities(pre);
                input = tail;
            }
        }
        let remaining = self.inline(input, false)?;
        if !remaining.is_empty() && !out.is_empty() {
            out.push('\n');
        }
        out += &remaining;
        Ok(out)
    }
}
