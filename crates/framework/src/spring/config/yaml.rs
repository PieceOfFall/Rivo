//! A bounded event walk retains key locations without constructing a YAML
//! value tree. Avoid resolving tags or expanding aliases on repository input.
use super::resources::Setting;
use anyhow::{Result, anyhow, bail, ensure};
use rivo_core::Budget;
use saphyr_parser::{Event, Parser};

enum Container {
    Map {
        prefix: String,
        key: Option<(String, usize)>,
    },
    Seq {
        prefix: String,
        index: usize,
    },
}

fn next(stack: &mut [Container], line: usize) -> Result<(String, usize)> {
    Ok(match stack.last_mut() {
        Some(Container::Map { prefix, key }) => {
            let (name, line) = key.take().ok_or_else(|| anyhow!("complex YAML key"))?;
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}.{name}")
            };
            (path, line)
        }
        Some(Container::Seq { prefix, index }) => {
            let path = format!("{prefix}[{index}]");
            *index += 1;
            (path, line)
        }
        None => (String::new(), line),
    })
}

pub(super) fn parse(input: &str, budget: &Budget) -> Result<Vec<Setting>> {
    let mut stack = vec![];
    let mut doc = 0;
    let mut output = vec![];
    let mut bytes = 0;
    for (n, event) in Parser::new_from_str(input).enumerate() {
        if n % 128 == 0 {
            budget.check()?;
        }
        ensure!(
            n <= 200_000 && bytes <= 8 * 1024 * 1024,
            "YAML budget exceeded"
        );
        let (event, span) = event.map_err(|_| anyhow!("invalid YAML"))?;
        let line = span.start.line();
        match event {
            Event::DocumentStart(_) => {
                doc += 1;
            }
            Event::MappingStart(..) | Event::SequenceStart(..) => {
                ensure!(stack.len() < 48, "YAML nesting limit exceeded");
                let (prefix, _) = next(&mut stack, line)?;
                ensure!(prefix.len() <= 1024, "YAML key too long");
                stack.push(if matches!(event, Event::MappingStart(..)) {
                    Container::Map { prefix, key: None }
                } else {
                    Container::Seq { prefix, index: 0 }
                });
            }
            Event::MappingEnd | Event::SequenceEnd => {
                stack.pop();
            }
            Event::Scalar(value, ..) => {
                if let Some(Container::Map { key, .. }) = stack.last_mut()
                    && key.is_none()
                {
                    ensure!(value.len() <= 1024, "YAML key too long");
                    *key = Some((value.into_owned(), line));
                } else {
                    let (key, line) = next(&mut stack, line)?;
                    if !key.is_empty() {
                        bytes += key.len() + value.len();
                        output.push(Setting {
                            key,
                            line,
                            value: value.into_owned(),
                            doc,
                        });
                    }
                }
            }
            Event::Alias(_) => bail!("YAML aliases are not expanded"),
            _ => {}
        }
    }
    Ok(output)
}
