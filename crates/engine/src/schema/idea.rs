//! IDEA advertises result contracts and optional hints independently from
//! executable inputs. Only descriptors use hints. Authorization is determined
//! by the tool binding and the permissions of the active project.
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize)]
struct Metadata {
    outputs: HashMap<String, Value>,
    annotations: HashMap<String, Value>,
}
pub(super) const CONTRACT: &str = include_str!("../../protocol/idea/2026.3.1.json");
static WIRE: LazyLock<Metadata> =
    LazyLock::new(|| serde_json::from_str(CONTRACT).expect("invalid bundled IDEA MCP metadata"));

pub(crate) fn annotate(name: &str, descriptor: &mut Value) {
    if let Some(schema) = WIRE.outputs.get(name) {
        descriptor["outputSchema"] = schema.clone();
    }
    if let Some(hints) = WIRE.annotations.get(name) {
        descriptor["annotations"] = hints.clone();
    } else if let Some(obj) = descriptor.as_object_mut() {
        obj.remove("annotations");
    }
}

/// Detect drift in debug builds using only the subset of JSON Schema in the
/// pinned contract. The independent SDK tests exercise the full wire format.
#[cfg(debug_assertions)]
pub(crate) fn check(name: &str, result: &Value) -> anyhow::Result<()> {
    if let Some(schema) = WIRE.outputs.get(name) {
        validate(schema, result, name)?;
    }
    Ok(())
}

#[cfg(debug_assertions)]
fn validate(schema: &Value, v: &Value, path: &str) -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    let matches = |s: &str| match s {
        "string" => v.is_string(),
        "integer" => v.is_i64() || v.is_u64(),
        "boolean" => v.is_boolean(),
        "number" => v.is_number(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        "null" => v.is_null(),
        _ => false,
    };
    let kind = &schema["type"];
    ensure!(
        kind.as_str().is_some_and(matches)
            || kind
                .as_array()
                .is_some_and(|items| items.iter().filter_map(Value::as_str).any(matches)),
        "Output type mismatch for {path}, expected {kind}"
    );
    if let Some(values) = schema["enum"].as_array() {
        ensure!(values.contains(v), "Output enum mismatch for {path}");
    }
    if let Some(obj) = v.as_object() {
        if let Some(fields) = schema["required"].as_array() {
            for key in fields.iter().filter_map(Value::as_str) {
                ensure!(obj.contains_key(key), "Missing output field {path}.{key}");
            }
        }
        for (key, item) in obj {
            let child = schema["properties"]
                .get(key)
                .or_else(|| schema.get("additionalProperties"));
            if let Some(rule) = child {
                validate(rule, item, &format!("{path}.{key}"))?;
            }
        }
    }
    if let Some(items) = v.as_array() {
        let element = schema.get("items").context("Incomplete array schema")?;
        for (idx, item) in items.iter().enumerate() {
            validate(element, item, &format!("{path}[{idx}]"))?;
        }
    }
    Ok(())
}
