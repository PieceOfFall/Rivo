use super::Mapper;
use anyhow::{Context, Result, ensure};
use quick_xml::{Reader, events::Event};
use std::collections::HashSet;

impl Mapper {
    /// Expand local include fragments without evaluating OGNL expressions.
    /// Dynamic XML and property placeholders remain visible to the caller.
    pub fn statement_sql(&self, id: &str, text: &str) -> Result<Option<String>> {
        let Some(s) = self.statements.iter().find(|s| s.id == id) else {
            return Ok(None);
        };
        let mut result = String::new();
        self.expand(
            text.get(s.content.clone()).context("Stale mapper")?,
            text,
            &mut HashSet::new(),
            &mut result,
            &mut 0,
        )?;
        Ok(Some(result.trim().to_owned()))
    }

    fn expand(
        &self,
        body: &str,
        src: &str,
        active: &mut HashSet<String>,
        out: &mut String,
        steps: &mut usize,
    ) -> Result<()> {
        let mut reader = Reader::from_str(body);
        loop {
            let first = reader.buffer_position() as usize;
            let event = reader.read_event()?;
            *steps += 1;
            ensure!(*steps <= 200_000, "Excessive MyBatis fragment expansion");
            let original = &body[first..reader.buffer_position() as usize];
            match event {
                Event::Empty(ref tag) if tag.local_name().as_ref() == b"include" => {
                    let Some(attr) = tag.try_get_attribute("refid")? else {
                        out.push_str(original);
                        continue;
                    };
                    let name = attr.decode_and_unescape_value(tag.decoder())?;
                    let key = name
                        .strip_prefix(&format!("{}.", self.namespace.text))
                        .unwrap_or(&name);
                    if let Some(range) = self.fragments.get(key) {
                        ensure!(
                            active.len() < 32 && active.insert(key.to_string()),
                            "Cyclic or deeply nested MyBatis include {key}"
                        );
                        self.expand(
                            src.get(range.clone()).context("Stale SQL fragment")?,
                            src,
                            active,
                            out,
                            steps,
                        )?;
                        active.remove(key);
                    } else {
                        out.push_str(original);
                    }
                }
                Event::CData(data) => out.push_str(&data.decode()?),
                Event::Comment(_) => {}
                Event::Eof => break,
                _ => out.push_str(original),
            }
            ensure!(out.len() <= 2 * 1024 * 1024, "SQL expansion exceeds 2 MiB");
        }
        Ok(())
    }
}
