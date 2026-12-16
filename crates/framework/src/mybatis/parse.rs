use super::{Binding, BindingKind, Mapper, Statement, XmlValue};
use anyhow::{Context, Result, bail, ensure};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use rivo_core::Budget;
use std::collections::BTreeMap;

type Attrs = BTreeMap<String, XmlValue>;

struct Open {
    tag: String,
    start: usize,
    attrs: Attrs,
}
impl Open {
    fn get(&self, key: &str) -> Option<String> {
        self.attrs.get(key).map(|a| a.text.clone())
    }
}

/// quick-xml borrows the attribute bytes directly from the input slice. Keep
/// their positions even for repeated attributes and non-ASCII encodings.
fn attributes(source: &str, tag: &BytesStart<'_>) -> Result<Attrs> {
    let mut out = Attrs::new();
    for attribute in tag.attributes() {
        let attr = attribute?;
        let bytes = attr.value.as_ref();
        let start = (bytes.as_ptr() as usize)
            .checked_sub(source.as_ptr() as usize)
            .context("XML attribute is not borrowed from source")?;
        let end = start
            .checked_add(bytes.len())
            .context("Invalid XML attribute range")?;
        ensure!(
            source.as_bytes().get(start..end) == Some(bytes),
            "Invalid XML attribute range"
        );
        out.insert(
            std::str::from_utf8(attr.key.as_ref())?.to_owned(),
            XmlValue {
                text: attr.decode_and_unescape_value(tag.decoder())?.into_owned(),
                range: start..end,
            },
        );
    }
    Ok(out)
}

impl Mapper {
    pub fn parse(text: &str, budget: &Budget) -> Result<Option<Self>> {
        let mut reader = Reader::from_str(text);
        let mut mapper = None;
        let mut stack: Vec<Open> = vec![];
        let mut count = 0;
        loop {
            if count % 256 == 0 {
                budget.check()?;
            }
            count += 1;
            ensure!(
                count <= 1_000_000 && stack.len() <= 256,
                "Mapper is too complex"
            );
            let start = reader.buffer_position() as usize;
            let event = reader.read_event()?;
            let end = reader.buffer_position() as usize;
            let empty = matches!(event, Event::Empty(_));
            match event {
                Event::Start(tag) | Event::Empty(tag) => {
                    let name = std::str::from_utf8(tag.local_name().as_ref())?.to_owned();
                    if stack.is_empty() {
                        if name != "mapper" {
                            return Ok(None);
                        }
                        ensure!(mapper.is_none(), "Multiple mapper elements");
                        let mut attrs = attributes(text, &tag)?;
                        let Some(namespace) = attrs.remove("namespace") else {
                            return Ok(None);
                        };
                        mapper = Some(Mapper {
                            namespace,
                            statements: vec![],
                            bindings: vec![],
                            fragments: BTreeMap::new(),
                        });
                        if empty {
                            break;
                        }
                        stack.push(Open {
                            tag: name,
                            start: end,
                            attrs,
                        });
                        continue;
                    }
                    let m = mapper.as_mut().context("Expected a mapper root")?;
                    let attrs = attributes(text, &tag)?;
                    let open = Open {
                        tag: name,
                        start: end,
                        attrs,
                    };
                    for (key, v) in &open.attrs {
                        let kind = match (open.tag.as_str(), key.as_str()) {
                            ("select" | "insert" | "update" | "delete", "id")
                                if stack.len() == 1 =>
                            {
                                BindingKind::Statement
                            }
                            ("association" | "collection" | "arg" | "idArg" | "case", "select") => {
                                BindingKind::NestedSelect
                            }
                            ("resultMap", "type") | (_, "resultType" | "javaType" | "ofType") => {
                                BindingKind::ResultType
                            }
                            (_, "parameterType") => BindingKind::ParameterType,
                            ("id" | "result" | "association" | "collection", "property") => {
                                BindingKind::Property
                            }
                            _ => continue,
                        };
                        let owner = stack.iter().rev().find_map(|o| {
                            o.get("ofType")
                                .or_else(|| o.get("javaType"))
                                .or_else(|| o.get("type"))
                        });
                        m.bindings.push(Binding {
                            kind,
                            value: v.clone(),
                            owner,
                        });
                    }
                    if empty {
                        if stack.len() == 1 {
                            m.close(open, end)?;
                        }
                    } else {
                        stack.push(open);
                    }
                }
                Event::End(_) => {
                    let open = stack.pop().context("Unmatched element")?;
                    if stack.len() == 1 {
                        mapper
                            .as_mut()
                            .context("Missing mapper")?
                            .close(open, start)?;
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        if !stack.is_empty() {
            bail!("Unclosed MyBatis XML element");
        }
        Ok(mapper)
    }

    fn close(&mut self, tag: Open, end: usize) -> Result<()> {
        let Some(id) = tag.get("id") else {
            return Ok(());
        };
        let content = tag.start..end;
        match tag.tag.as_str() {
            "select" | "insert" | "update" | "delete" => self.statements.push(Statement {
                id,
                content,
                result_map: tag.get("resultMap"),
                result_type: tag.get("resultType"),
                operation: tag.tag,
            }),
            "sql" => {
                self.fragments.insert(id, content);
            }
            _ => {}
        }
        Ok(())
    }
}
