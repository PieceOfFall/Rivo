//! An apply request always names a plan previously returned by the read-only tool.
use super::{Invocation, Registry};
use crate::schema::{Access, choices, int, string, tool};
use anyhow::Result;
use rivo_refactor::signature;
use serde_json::{Value, json};

pub(super) fn register(registry: &mut Registry) {
    let parameters = json!({"type":"array","maxItems":128,"items":{"oneOf":[
        {"type":"object","required":["from"],"additionalProperties":false,
         "properties":{"from":{"type":"integer","minimum":1}}},
        {"type":"object","required":["name","type","defaultValue"],"additionalProperties":false,
         "properties":{"name":string(),"type":choices(&["boolean","int","long","String"]),
            "defaultValue":{"type":["boolean","integer","string"]}}}
    ]}});
    for (name, description) in [
        (
            "preview_change_signature",
            "Preview a Java method parameter change across source overrides and callers. Returns a unified diff and a planId.",
        ),
        (
            "change_signature",
            "Recompute a reviewed Java signature change and apply only if planId still matches.",
        ),
    ] {
        let mut spec = tool(name,description).enhanced()
            .req("symbolFqn",string(),"Exact Java method signature, for example demo.Api.label(String,int).")
            .req("parameters",parameters.clone(),"Ordered list. Use {\"from\":2} for the second original parameter, omit unused ones, or add {\"name\":\"verbose\",\"type\":\"boolean\",\"defaultValue\":false}.")
            .opt("timeout", int(),"Time limit in milliseconds.");
        if name == "change_signature" {
            spec = spec
                .req(
                    "planId",
                    string(),
                    "Hash returned by preview_change_signature for these exact edits.",
                )
                .access(Access::Write);
        }
        registry.blocking(spec, run);
    }
}

fn run(i: Invocation) -> Result<Value> {
    super::review::run(i, "preview_change_signature", signature::plan)
}
