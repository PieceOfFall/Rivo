use super::{Invocation, Registry};
use crate::schema::{Access, boolean, choices, int, string, tool};
use crate::{number, string as param};
use anyhow::{Context, Result, ensure};
use rivo_core::ReadOptions;
use serde_json::{Value, json};

pub(super) fn register(tools: &mut Registry) {
    tools.blocking(
        tool(
            "list_directory_tree",
            "List a project directory recursively in tree format.",
        )
        .req(
            "directoryPath",
            string(),
            "Relative directory, or . for the root.",
        )
        .opt(
            "maxDepth",
            int(),
            "Tree depth counting the root as 1 (default 5).",
        )
        .opt("timeout", int(), "Time limit in milliseconds."),
        tree,
    );
    let read_spec=tool("read_file","Read numbered lines from a file. Lines and UTF-16 columns are 1-based, offsets 0-based. End columns and offsets are exclusive.")
            .req("file_path",string(),"Project file, jar://...!/entry, jrt://...!/module/entry or file URL.")

            .opt("offset",int(),"First line (IDEA offset/limit variant).")
            .opt("limit",int(),"Maximum number of lines for head/tail display (at most 5000).")
            ;
    let read_spec = if tools.enhanced {
        read_spec
            .opt(
                "mode",
                choices(&["slice", "lines", "line_columns", "offsets", "indentation"]),
                "How to select text.",
            )
            .opt("start_line", int(), "First line.")
            .opt("end_line", int(), "Last line (inclusive in lines mode).")
            .opt("start_column", int(), "Start column.")
            .opt("end_column", int(), "End column.")
            .opt("start_offset", int(), "Start offset.")
            .opt("end_offset", int(), "End offset.")
            .opt(
                "max_lines",
                int(),
                "Maximum numbered lines (default 2000, max 5000).",
            )
            .opt("context_lines", int(), "Context lines per side.")
            .opt("include_siblings", boolean(), "Include sibling blocks.")
            .opt(
                "include_header",
                boolean(),
                "Include comments and annotations above the anchor.",
            )
            .opt(
                "max_levels",
                int(),
                "Number of enclosing indentation levels.",
            )
    } else {
        read_spec
    };
    tools.asynchronous(read_spec, read);
    tools.blocking(
        tool(
            "create_new_file",
            "Create a file and missing parent directories within the project.",
        )
        .req("pathInProject", string(), "Project-relative filename.")
        .opt("text", string(), "Initial file contents.")
        .opt(
            "overwrite",
            boolean(),
            "Replace an existing file (default false).",
        )
        .access(Access::Write),
        create,
    );
    tools.blocking(
        tool("apply_patch","Apply a Codex patch or unified Git diff after checking all paths and original contents.")
            .opt("input",string(),"Patch text.")
            .opt("patch",string(),"Alias for input.")
            .access(Access::Write),patch);
}
fn tree(i: Invocation) -> Result<Value> {
    i.workspace.project.tree(
        param(&i.args, "directoryPath")?,
        if !i.enhanced && i.args["maxDepth"].as_i64().is_some_and(|n| n < 0) {
            0
        } else {
            number(&i.args, "maxDepth", 5)?
        },
        &i.budget,
    )
}
async fn read(i: Invocation) -> Result<Value> {
    let project = &i.workspace.project;
    let raw = param(&i.args, "file_path")?;
    if !i.enhanced {
        for key in ["offset", "limit"] {
            ensure!(
                i.args[key].as_i64().is_none_or(|n| n > 0),
                "{key} must be > 0"
            );
        }
        ensure!(
            i.args["limit"].as_u64().is_none_or(|n| n <= 5000),
            "limit must be <= 5000"
        );
    }
    let path = std::path::Path::new(raw);
    let text = if let Some(dump) = i.workspace.debugger.read_dump(path) {
        dump?
    } else if i.workspace.runs.owns_output(path) {
        let logs = rivo_core::Project::open(project.cache_dir()?.join("runs"))?;
        logs.text(path)?
    } else {
        let ws = i.workspace.clone();
        let name = raw.to_string();
        let budget = i.budget.clone();
        let contents =
            tokio::task::spawn_blocking(move || ws.libraries.read(&ws.project, &name, &budget))
                .await?;
        match contents {
            Err(err)
                if !i.enhanced
                    && err
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                anyhow::bail!("File {raw} doesn't exist or can't be opened")
            }
            result => result?.render(&i.budget).await?,
        }
    };
    let options: ReadOptions = serde_json::from_value(i.args)?;
    Ok(json!(options.render(&text)?))
}
fn create(i: Invocation) -> Result<Value> {
    let args = i.args;
    let project = &i.workspace.project;
    let name = param(&args, "pathInProject")?;
    let overwrite = args["overwrite"].as_bool().unwrap_or(false);
    if let Err(error) = project.create_file(name, args["text"].as_str(), overwrite, &i.budget) {
        if !i.enhanced {
            let relative = project.relative(name)?;
            let path = project.root().join(&relative);
            if project.subproject(name).is_ok() {
                ensure!(
                    overwrite,
                    "File already exists: {name}. Specify 'overwrite=true' to overwrite it"
                );
                let base = path.parent().unwrap_or(project.root()).display();
                let leaf = path.file_name().unwrap_or_default().to_string_lossy();
                let target = path.display();
                anyhow::bail!(
                    "Can't create file: {target}: Expected file instead of directory: file://{target}\n  basePath = {base}\n  relativePath = {leaf}"
                );
            }
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotADirectory)
                && let Some(file) = relative
                    .ancestors()
                    .skip(1)
                    .find(|p| project.require_file(p).is_ok())
            {
                let target = path.display();
                let base = project.root().join(file);
                if path.parent() == Some(&base) {
                    let parent = base.display();
                    let leaf = path.file_name().unwrap_or_default().to_string_lossy();
                    anyhow::bail!(
                        "Can't create file: {target}: Expected directory instead of file: file://{parent}\n  basePath = {parent}\n  relativePath = {leaf}"
                    );
                }
                anyhow::bail!(
                    "Can't create file: {target}: '{}' is not a directory in VFS",
                    base.display()
                );
            }
        }
        return Err(error);
    }
    i.workspace.index.invalidate(name);
    Ok(json!(if i.enhanced { "OK" } else { "[success]" }))
}
fn patch(i: Invocation) -> Result<Value> {
    let a = i.args["input"].as_str();
    let b = i.args["patch"].as_str();
    ensure!(
        !i.enhanced || a.is_none() || b.is_none() || a == b,
        "Conflicting input and patch parameters"
    );
    let result = if i.enhanced {
        let patch = a.or(b).context("Missing patch text")?;
        i.workspace.project.apply_patch(patch, &i.budget)?
    } else {
        let patch = a.or(b).context("input must be a non-empty string")?;
        i.workspace.project.apply_idea_patch(patch, &i.budget)?
    };
    i.workspace.index.rescan();
    Ok(json!(result))
}
