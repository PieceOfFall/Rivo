use super::{Invocation, Registry};
use crate::schema::{Access, boolean, string, tool};
use crate::string as param;
use anyhow::Result;
use rivo_inspection_kts as kts;
use serde_json::Value;

pub(super) fn register(registry: &mut Registry) {
    registry.asynchronous(tool("validate_inspection_kts","Check a Kotlin inspection against a JSON specification with positive and negative examples.")
        .req("inspectionKtsCode",string(),"Kotlin inspection script.")
        .req("pathToSpecification",string(),"Project-relative JSON specification.").access(Access::Execute).enhanced(),
        |i|async move{kts::validate(&i.workspace.project,param(&i.args,"inspectionKtsCode")?,param(&i.args,"pathToSpecification")?,&i.budget).await});
    registry.blocking(tool("generate_inspection_kts_api","Show the Kotlin inspection DSL and common PSI declarations available for Java or Kotlin.")
        .req("language",string(),"Java or Kotlin.")
        .opt("wrapInTags",boolean(),"Wrap the API reference in tags, default true."),
        |i|Ok(kts::reference::api(param(&i.args,"language")?,i.args["wrapInTags"].as_bool().unwrap_or(true)).into()));
    registry.blocking(
        tool(
            "generate_inspection_kts_examples",
            "Return executable inspection scripts for Kotlin, Java or both.",
        )
        .opt("language", string(), "Java, Kotlin or Any.")
        .opt(
            "includeAdditionalExamples",
            boolean(),
            "Include additional local and global examples.",
        ),
        |i| {
            Ok(kts::reference::examples(
                i.args["language"].as_str().unwrap_or("Any"),
                i.args["includeAdditionalExamples"]
                    .as_bool()
                    .unwrap_or(true),
            )
            .into())
        },
    );
    registry.asynchronous(tool("compile_inspection_kts","Compile a local or global Kotlin inspection without executing it.")
        .req("inspectionKtsCode",string(),"Kotlin inspection script.").access(Access::Execute),
        |i|async move{kts::compile_script(param(&i.args,"inspectionKtsCode")?,&i.budget).await});
    registry.asynchronous(
        tool(
            "run_inspection_kts",
            "Run a Kotlin script against one project file or supplied text. Executes user code.",
        )
        .req("inspectionKtsCode", string(), "Kotlin inspection script.")
        .req("contextPath", string(), "Source path inside the project.")
        .opt("targetFileContent", string(), "Optional in-memory source.")
        .access(Access::Execute),
        |i| async move {
            kts::run_file(
                &i.workspace.project,
                param(&i.args, "inspectionKtsCode")?,
                param(&i.args, "contextPath")?,
                i.args["targetFileContent"].as_str(),
                &i.budget,
            )
            .await
        },
    );
    registry.asynchronous(
        tool(
            "run_inspection_kts_project",
            "Compile once and inspect all project Java and Kotlin files. Executes user code.",
        )
        .req("inspectionKtsCode", string(), "Kotlin inspection script.")
        .access(Access::Execute),
        |i| async move {
            kts::project(
                &i.workspace.project,
                param(&i.args, "inspectionKtsCode")?,
                &i.budget,
            )
            .await
        },
    );
    let examples = serde_json::json!({"type":"array","items":{"type":"object","properties":{"id":string(),"projectPath":string(),"targetFilePath":string()},"required":["id","projectPath","targetFilePath"]}});
    registry.asynchronous(
        tool(
            "run_inspection_kts_examples",
            "Compile once and inspect a target file in each example project. Executes user code.",
        )
        .req("inspectionKtsCode", string(), "Kotlin inspection script.")
        .req(
            "examples",
            examples,
            "Cases inside the current root with id, projectPath and targetFilePath.",
        )
        .access(Access::Execute),
        |mut i| async move {
            let examples = serde_json::from_value(i.args["examples"].take())?;
            kts::examples(
                &i.workspace.project,
                param(&i.args, "inspectionKtsCode")?,
                examples,
                &i.budget,
            )
            .await
        },
    );
    registry.asynchronous(tool("generate_psi_tree","Parse a Java or Kotlin source snippet with the standalone Kotlin compiler and display PSI element names.")
        .req("code",string(),"Source snippet.")
        .req("language",string(),"Java or Kotlin."),tree);
}

async fn tree(i: Invocation) -> Result<Value> {
    Ok(kts::psi_tree(
        param(&i.args, "language")?,
        param(&i.args, "code")?,
        &i.budget,
    )
    .await?
    .into())
}
