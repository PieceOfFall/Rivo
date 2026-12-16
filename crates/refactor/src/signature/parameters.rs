//! Convert untrusted JSON into a single permutation shared by all overrides.
use crate::{Stop, target};
use anyhow::Result;
use rivo_syntax::Lang;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Deserialize, serde::Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Parameter {
    Keep {
        from: usize,
    },
    Add {
        name: String,
        #[serde(rename = "type")]
        ty: String,
        #[serde(rename = "defaultValue")]
        default: Value,
    },
}

pub(super) enum Slot {
    Keep(usize),
    Add {
        name: String,
        declaration: String,
        argument: String,
        kotlin: String,
    },
}

pub(super) struct Layout {
    pub slots: Vec<Slot>,
    /// Map original parameter number to its new position. None means removed.
    pub positions: Vec<Option<usize>>,
}

impl Layout {
    pub fn new(count: usize, params: &[Parameter]) -> Result<Self> {
        if count > 128 || params.len() > 128 {
            return Err(invalid("Use at most 128 parameters.").into());
        }
        let mut slots = Vec::new();
        let mut names = HashSet::new();
        let mut positions = vec![None; count];
        for (i, param) in params.iter().enumerate() {
            let slot = match param {
                Parameter::Keep { from } => {
                    let index = from.wrapping_sub(1);
                    let position = positions.get_mut(index).ok_or_else(|| {
                        invalid("from must be a 1-based index in the original declaration.")
                    })?;
                    if position.replace(i).is_some() {
                        return Err(invalid("Each original parameter can be selected once.").into());
                    }
                    Slot::Keep(index)
                }
                Parameter::Add { name, ty, default } => {
                    if !target::valid(name, Lang::Java) || !names.insert(name) {
                        return Err(invalid(
                            "New parameters need distinct, valid Java identifiers.",
                        )
                        .into());
                    }
                    let argument=literal(ty,default,Lang::Java)
                        .ok_or_else(||invalid("Supply a matching boolean, int, long or String literal of at most 4096 bytes."))?;
                    let kotlin = literal(ty, default, Lang::Kotlin)
                        .ok_or_else(|| invalid("Unsupported Kotlin value."))?;
                    let ty = if ty == "String" {
                        "java.lang.String"
                    } else {
                        ty
                    };
                    Slot::Add {
                        name: name.clone(),
                        declaration: format!("{ty} {name}"),
                        argument,
                        kotlin,
                    }
                }
            };
            slots.push(slot);
        }
        if count == slots.len() && positions.iter().enumerate().all(|(i, p)| *p == Some(i)) {
            return Err(invalid("The parameter list is unchanged.").into());
        }
        Ok(Self { slots, positions })
    }

    /// Inserting constants preserves Java's left-to-right evaluation order.
    /// In a permutation both members of every inversion must be safe to move.
    pub fn needs_pure_argument(&self, index: usize) -> bool {
        let Some(position) = self.positions[index] else {
            return true;
        };
        self.positions
            .iter()
            .enumerate()
            .any(|(other, p)| p.is_some_and(|p| (other < index) != (p < position)))
    }
}

fn invalid(hint: &str) -> Stop {
    Stop::new("invalid_parameters", hint)
}

fn literal(ty: &str, v: &Value, lang: Lang) -> Option<String> {
    match ty {
        "boolean" => Some(v.as_bool()?.to_string()),
        "int" => Some(i32::try_from(v.as_i64()?).ok()?.to_string()),
        "long" if lang == Lang::Kotlin && v.as_i64()? == i64::MIN => {
            Some("(-9223372036854775807L - 1L)".into())
        }
        "long" => Some(format!("{}L", v.as_i64()?)),
        "String" => {
            let text = v.as_str()?;
            if text.len() > 4096 {
                return None;
            }
            let mut out = String::from("\"");
            for c in text.chars() {
                match c {
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    '\"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '$' if lang == Lang::Kotlin => out.push_str("\\$"),
                    c if c.is_control() && lang == Lang::Kotlin => {
                        out.push_str(&format!("\\u{:04x}", c as u32))
                    }
                    c if c.is_control() => out.push_str(&format!("\\{:03o}", c as u32)),
                    c => out.push(c),
                }
            }
            out.push('\"');
            Some(out)
        }
        _ => None,
    }
}
