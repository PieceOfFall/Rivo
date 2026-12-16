//! IDEA's argument field uses a small double-quote grammar. The shell only
//! interprets a command when the caller explicitly selected shell execution.
use anyhow::{Context, Result, ensure};
use std::path::Path;
use tokio::process::Command;

/// Match Character.isWhitespace, including the file and record separators.
/// Unlike Rust's whitespace class, this excludes non-breaking spaces.
fn separator(ch: char) -> bool {
    matches!(ch, '\u{001c}'..='\u{001f}')
        || ch.is_whitespace() && !matches!(ch, '\u{0085}' | '\u{00a0}' | '\u{2007}' | '\u{202f}')
}

/// Keep empty tokens and unclosed final tokens. A backslash escapes a double
/// quote only, so Windows paths and regular expressions keep their slashes.
pub fn literal_arguments(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut chars = text.chars().peekable();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    while let Some(ch) = chars.next() {
        if !quoted && separator(ch) {
            if started {
                args.push(std::mem::take(&mut word));
                started = false;
            }
            continue;
        }
        started = true;
        match ch {
            '"' => quoted = !quoted,
            '\\' if chars.peek() == Some(&'"') => {
                chars.next();
                word.push('"');
            }
            _ => word.push(ch),
        }
    }
    if started {
        args.push(word);
    }
    args
}

fn direct(args: &[String], cwd: &Path) -> Result<Command> {
    let (exe, rest) = args.split_first().context("Empty command")?;
    let mut cmd = Command::new(exe);
    cmd.args(rest).current_dir(cwd);
    Ok(cmd)
}

pub fn idea_terminal(command: &str, shell: bool, cwd: &Path) -> Result<Command> {
    ensure!(
        !command.trim().is_empty(),
        "Can't execute command line '<null>': Executable is not specified"
    );
    if shell {
        terminal(command, true, cwd)
    } else {
        let args = literal_arguments(command);
        ensure!(
            !args.first().is_some_and(String::is_empty),
            "Can't execute command line '\"\"': Executable is not specified"
        );
        direct(&args, cwd)
    }
}

/// Enhanced mode also accepts POSIX-style quoting for a direct launch.
/// Splitting a command string never performs expansion or redirection.
pub fn terminal(command: &str, shell: bool, cwd: &Path) -> Result<Command> {
    ensure!(!command.trim().is_empty(), "Empty command");
    if !shell {
        return direct(
            &shlex::split(command).context("Unbalanced quotes in command")?,
            cwd,
        );
    }
    #[cfg(unix)]
    let mut cmd = Command::new(std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
    #[cfg(unix)]
    cmd.arg("-c");
    #[cfg(windows)]
    let mut cmd = Command::new("cmd.exe");
    #[cfg(windows)]
    cmd.args(["/D", "/C"]);
    cmd.arg(command).current_dir(cwd);
    Ok(cmd)
}
