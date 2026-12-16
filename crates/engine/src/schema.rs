pub(crate) mod idea;
pub(crate) mod wire_text;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Execute,
    Shell,
    Database,
}
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub input: Value,
    pub access: Access,
    pub enhanced: bool,
}

pub fn string() -> Value {
    json!({"type":"string"})
}
pub fn int() -> Value {
    json!({"type":"integer"})
}
pub fn boolean() -> Value {
    json!({"type":"boolean"})
}
pub fn strings() -> Value {
    json!({"type":"array","items":string()})
}
pub fn choices(values: &[&str]) -> Value {
    json!({"type":"string","enum":values})
}
pub fn tool(name: &'static str, description: &'static str) -> Tool {
    Tool {
        name,
        description,
        access: Access::Read,
        enhanced: false,
        input: json!({"type":"object","properties":{},"required":[]}),
    }
    .opt(
        "projectPath",
        string(),
        "Absolute project path or directory within a configured project.",
    )
}
impl Tool {
    pub fn opt(mut self, name: &str, mut schema: Value, description: &str) -> Self {
        schema["description"] = description.into();
        self.input["properties"][name] = schema;
        self
    }
    pub fn req(mut self, name: &str, schema: Value, description: &str) -> Self {
        self.input["required"]
            .as_array_mut()
            .expect("required is an array")
            .push(name.into());
        self.opt(name, schema, description)
    }
    pub fn access(mut self, access: Access) -> Self {
        self.access = access;
        self
    }
    pub fn enhanced(mut self) -> Self {
        self.enhanced = true;
        self
    }
    pub fn descriptor(&self) -> Value {
        let read = self.access == Access::Read && self.name != "execute_tool";
        json!({"name":self.name,"description":self.description,
            "inputSchema":self.input,
            "annotations":{"readOnlyHint":read,"destructiveHint":!read,"openWorldHint":matches!(self.access, Access::Execute|Access::Shell|Access::Database)|| self.name=="execute_tool"}})
    }

    pub fn validate(&self, args: &Value) -> Result<()> {
        let obj = args.as_object().context("Expected a JSON object")?;
        for key in self.input["required"].as_array().unwrap() {
            let name = key.as_str().unwrap();
            ensure!(!args[name].is_null(), "Missing required parameter: {name}");
        }
        for (key, value) in obj {
            let prop = &self.input["properties"][key];
            ensure!(!prop.is_null(), "Unknown parameter: {key}");
            if value.is_null() {
                continue;
            }
            let kind = prop["type"].as_str().unwrap_or("");
            let fits = match kind {
                "string" => value.is_string(),
                "integer" => value.is_i64() || value.is_u64(),
                "boolean" => value.is_boolean(),
                "number" => value.is_number(),
                "array" => value.is_array(),
                "object" => value.is_object(),
                _ => false,
            };
            ensure!(fits, "Parameter {key} must be {kind}");
            if let Some(values) = prop["enum"].as_array() {
                ensure!(
                    values.contains(value),
                    "Unexpected value for {key}, expected one of {}",
                    prop["enum"]
                );
            }
        }
        Ok(())
    }

    pub fn from_flags(&self, flags: &[String]) -> Result<Value> {
        let mut result = json!({});
        for pair in flags.chunks(2) {
            let key = pair[0]
                .strip_prefix("--")
                .context("Expected --parameter value")?;
            let Some(value) = pair.get(1) else {
                bail!("Parameter '{key}' requires a value")
            };
            ensure!(result.get(key).is_none(), "Repeated parameter '{key}'");
            let prop = &self.input["properties"][key];
            result[key] = match prop["type"].as_str() {
                Some("string") => value.clone().into(),
                Some(_) => serde_json::from_str(value)
                    .with_context(|| format!("Invalid JSON for '{key}'"))?,
                None => bail!("Unknown parameter: {key}"),
            };
        }
        Ok(result)
    }
}
