use super::{Invocation, Registry, review};
use crate::schema::{Access, int, string, tool};
use anyhow::Result;
use serde_json::Value;

const METHOD: &str = "preview_extract_method";
const VARIABLE: &str = "preview_extract_variable";

pub(super) fn register(registry: &mut Registry) {
    for (name, help, preview) in [
        (
            METHOD,
            "Preview extracting consecutive Java statements into a private method. Returns parameters, output, diff and planId.",
            METHOD,
        ),
        (
            "extract_method",
            "Recheck and apply a reviewed Java method extraction with its planId.",
            METHOD,
        ),
        (
            VARIABLE,
            "Preview replacing one Java expression with an explicitly typed final local. Returns the variable, diff and planId.",
            VARIABLE,
        ),
        (
            "extract_variable",
            "Recheck and apply a reviewed local variable extraction with its planId.",
            VARIABLE,
        ),
    ] {
        let mut spec = tool(name, help).enhanced()
            .req("filePath",string(),"Project-relative Java source file.")
            .req("startLine",int(),"First selected line, starting at one.")
            .req("endLine",int(),"Last selected line, inclusive.")
            .opt("startColumn",int(),"First included UTF-16 column, starting at one. Defaults to line start.")
            .opt("endColumn",int(),"First excluded UTF-16 column on the last line, starting at one. Defaults to line end.")
            .req("newName",string(), if preview == METHOD { "Unused Java method name." } else { "Unused Java local name." })
            .opt("timeout",int(),"Time limit in milliseconds.");
        if name != preview {
            spec = spec
                .req(
                    "planId",
                    string(),
                    &format!("Exact planId returned by {preview}."),
                )
                .access(Access::Write);
        }
        if preview == METHOD {
            registry.blocking(spec, method);
        } else {
            registry.blocking(spec, variable);
        }
    }
}

fn method(i: Invocation) -> Result<Value> {
    review::run(i, METHOD, rivo_refactor::extract::plan)
}

fn variable(i: Invocation) -> Result<Value> {
    review::run(i, VARIABLE, rivo_refactor::variable::plan)
}
