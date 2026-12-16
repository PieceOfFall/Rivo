use super::{Invocation, Registry};
use crate::schema::{Access, boolean, choices, int, string, tool};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

const MARKER: &str = "<<<...content truncated...>>>";

pub(super) fn register(registry: &mut Registry) {
    registry.asynchronous(
        tool(
            "execute_terminal_command",
            "Run a command in the trusted project directory. Requires explicit shell permission.",
        )
        .req("command", string(), "Command line.")
        .opt(
            "executeInShell",
            boolean(),
            "Run through the user's shell instead of a literal process launch.",
        )
        .opt(
            "reuseExistingTerminalWindow",
            boolean(),
            "Accepted for headless compatibility. Each command has its own process.",
        )
        .opt("timeout", int(), "Milliseconds before termination.")
        .opt(
            "maxLinesCount",
            int(),
            "Maximum lines including the truncation marker. Default 2000.",
        )
        .opt(
            "truncateMode",
            choices(&["START", "MIDDLE", "END", "NONE"]),
            "Portion of output to retain.",
        )
        .access(Access::Shell),
        execute,
    );
}

async fn execute(i: Invocation) -> Result<Value> {
    let command = crate::string(&i.args, "command")?;
    let shell = i.args["executeInShell"].as_bool().unwrap_or(false);
    if !i.enhanced && i.args["maxLinesCount"].as_i64().is_some_and(|n| n <= 2) {
        anyhow::bail!("MCP tool call has been failed: maxLinesCount must be greater than 2");
    }
    let max_lines = crate::number(&i.args, "maxLinesCount", 2000)?;
    ensure!(max_lines > 2, "maxLinesCount must be greater than 2");
    let mode = i.args["truncateMode"].as_str().unwrap_or("START");
    let prepare = if i.enhanced {
        rivo_process::terminal
    } else {
        rivo_process::idea_terminal
    };
    let cmd = prepare(command, shell, i.workspace.project.root())?;
    let program = cmd.as_std().get_program().to_string_lossy().into_owned();
    let out = rivo_process::run_merged(cmd, &i.budget, 1024 * 1024).await.map_err(|error| {
        if !i.enhanced && !shell
            && let Some(source) = error.downcast_ref::<std::io::Error>()
            && matches!(source.kind(),std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied)
            && let Some(code) = source.raw_os_error()
        {
            // Do not repeat command arguments in an error. They may include secrets.
            let reason = source.to_string();
            let detail = reason.strip_suffix(&format!(" (os error {code})")).unwrap_or(&reason);
            let directory = i.workspace.project.root().display();
            return anyhow::anyhow!("Can't execute command line '{program}': Cannot run program \"{program}\" (in directory \"{directory}\"): Exec failed, error: {code} ({detail}) ");
        }
        error
    })?;
    let mut output = out.text();
    if !i.enhanced && output.contains("\r\n") {
        output = output.replace("\r\n", "\n");
    }
    let mut result = json!({"command_output":truncate(output,max_lines,mode,i.enhanced)});
    if let Some(code) = out.code {
        result["command_exit_code"] = code.into()
    }
    if out.timed_out {
        result["is_timed_out"] = true.into()
    }
    Ok(result)
}

fn truncate(output: String, n: usize, mode: &str, enhanced: bool) -> String {
    let mut result = if mode == "NONE" || output.split('\n').nth(n).is_none() {
        output
    } else {
        let front = match mode {
            "START" => n - 1,
            "END" => 0,
            _ => n / 2,
        };
        let back = match mode {
            "MIDDLE" if !enhanced => n / 2 - 1,
            _ => n - 1 - front,
        };
        let first: usize = output.split_inclusive('\n').take(front).map(str::len).sum();
        let last = output
            .rmatch_indices('\n')
            .take(back)
            .last()
            .map_or(output.len(), |(i, _)| i);
        format!("{}{MARKER}{}", &output[..first], &output[last..])
    };
    let mut used = 0;
    for (at, ch) in result.char_indices() {
        used += if enhanced { 1 } else { ch.len_utf16() };
        if used > 65_536 {
            result.truncate(at);
            result.push_str(MARKER);
            break;
        }
    }
    result
}
