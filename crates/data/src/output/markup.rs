use super::{Export, Grid};
use anyhow::{Result, bail, ensure};
use rivo_core::Budget;
use serde_json::Value;
use std::fmt::Write;

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn delimited<'a>(
    buf: &mut String,
    sep: char,
    row_number: Option<&'a str>,
    fields: impl Iterator<Item = &'a str>,
) {
    for (n, s) in row_number.into_iter().chain(fields).enumerate() {
        if n > 0 {
            buf.push(sep);
        }
        if s.contains([sep, '\n', '\r', '"']) || s.trim() != s {
            buf.push('"');
            buf.push_str(&s.replace('"', "\"\""));
            buf.push('"');
        } else {
            buf.push_str(s);
        }
    }
    buf.push('\n');
}
pub(super) fn write(g: &Grid, request: &Export, budget: &Budget) -> Result<String> {
    let name = request.extractor_name.as_str();
    let options = &request.export_config;
    let delimiter = match name {
        "CSV" => Some(','),
        "TSV" => Some('\t'),
        "Pipe-separated" => Some('|'),
        "Semicolon-separated" => Some(';'),
        _ => None,
    };
    let header = (0..g.width()).map(|c| g.name(c)).collect::<Vec<_>>();
    let mut out = String::new();
    if let Some(sep) = delimiter {
        if options.add_column_header.unwrap_or(true) {
            delimited(
                &mut out,
                sep,
                options.add_row_header.then_some("#"),
                header.iter().map(String::as_str),
            );
        }
        for row in 0..g.height() {
            budget.check()?;
            let number = options.add_row_header.then(|| (row + 1).to_string());
            delimited(
                &mut out,
                sep,
                number.as_deref(),
                (0..g.width()).map(|c| g.cell(row, c).unwrap_or("")),
            );
            ensure!(out.len() <= 64 * 1024 * 1024, "Export exceeds 64 MiB");
        }
        return Ok(out);
    }
    if name == "JSON" || name == "Python-DataFrame" {
        let mut unique = std::collections::HashSet::new();
        ensure!(
            header.iter().all(|k| unique.insert(k)),
            "Duplicate column labels. Alias them before JSON export"
        );
        if name == "Python-DataFrame" {
            out.push_str("import pandas as pd\n\ndf = pd.DataFrame([\n");
        } else {
            out.push_str("[\n");
        }
        for row in 0..g.height() {
            budget.check()?;
            if row > 0 {
                out.push_str(",\n");
            }
            out.push_str("  {");
            for (col, h) in header.iter().enumerate() {
                if col > 0 {
                    out.push_str(", ");
                }
                write!(out, "{}: ", serde_json::to_string(h)?)?;
                let typed = g.typed(row, col);
                if name == "Python-DataFrame" {
                    match typed {
                        Value::Bool(true) => out.push_str("True"),
                        Value::Bool(false) => out.push_str("False"),
                        Value::Null => out.push_str("None"),
                        Value::Array(_) | Value::Object(_) => {
                            out.push_str(&serde_json::to_string(&typed.to_string())?)
                        }
                        _ => out.push_str(&typed.to_string()),
                    }
                } else {
                    out.push_str(&typed.to_string());
                }
            }
            out.push('}');
            ensure!(out.len() <= 64 * 1024 * 1024, "Export exceeds 64 MiB");
        }
        out.push_str(if name == "Python-DataFrame" {
            "\n])\n"
        } else {
            "\n]\n"
        });
        return Ok(out);
    }
    let html = name.starts_with("HTML");
    if html {
        out.push_str("<!doctype html><meta charset=\"utf-8\"><table>\n");
    }
    if name == "XML" {
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rows>\n");
    }
    for i in 0..=g.height() {
        budget.check()?;
        let cells = |c: usize| {
            if i == 0 {
                header[c].as_str()
            } else {
                g.cell(i - 1, c).unwrap_or("")
            }
        };
        match name {
            "Markdown" | "Pretty" => {
                out.push('|');
                for c in 0..g.width() {
                    let value = cells(c)
                        .replace('\\', "\\\\")
                        .replace('|', "\\|")
                        .replace('\r', "")
                        .replace('\n', "<br>");
                    write!(out, " {value} |")?;
                }
                out.push('\n');
                if i == 0 {
                    writeln!(out, "|{}", " --- |".repeat(g.width()))?;
                }
            }
            "XML" if i == 0 => continue,
            "XML" => {
                out.push_str("  <row>\n");
                for (c, h) in header.iter().enumerate() {
                    let attr = escape(h);
                    if g.cell(i - 1, c).is_none() {
                        writeln!(out, "    <field name=\"{attr}\" null=\"true\"/>")?;
                    } else {
                        writeln!(
                            out,
                            "    <field name=\"{attr}\">{}</field>",
                            escape(cells(c))
                        )?;
                    }
                }
                out.push_str("  </row>\n");
            }
            _ if html => {
                let tag = if i == 0 { "th" } else { "td" };
                out.push_str("<tr>");
                for c in 0..g.width() {
                    write!(out, "<{tag}>{}</{tag}>", escape(cells(c)))?;
                }
                out.push_str("</tr>\n");
            }
            _ => bail!("Unsupported data extractor"),
        }
        ensure!(out.len() <= 64 * 1024 * 1024, "Export exceeds 64 MiB");
    }
    if html {
        out.push_str("</table>\n");
    }
    if name == "XML" {
        out.push_str("</rows>\n");
    }
    Ok(out)
}
