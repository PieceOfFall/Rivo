use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::{fs, process::Command};

#[tokio::test]
async fn git_discovers_roots_and_counts_before_truncating() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    for child in ["first", "next"] {
        let path = dir.join(child);
        fs::create_dir(&path)?;
        let run = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .args(args)
                    .current_dir(&path)
                    .status()
                    .unwrap()
                    .success()
            )
        };
        run(&["init", "--quiet", "-b", "main"]);
        fs::write(path.join("tracked"), "x")?;
        run(&["add", "tracked"]);
        fs::write(path.join("tracked"), "y")?;
        fs::write(path.join("a new file"), "z")?;
    }
    let e = Engine::new(&[dir.to_owned()], Config::default())?;
    let roots = e
        .call("get_repositories", json!({}), Default::default())
        .await?;
    assert_eq!(roots["roots"].as_array().unwrap().len(), 2);
    assert_eq!(roots["roots"][0]["vcsName"], "Git");
    let result = e
        .call(
            "git_status",
            json!({"repositoryPathRelativeToProject":"first/tracked","limit":1}),
            Default::default(),
        )
        .await?;
    let status = &result["repositories"][0];
    assert_eq!(status["totalEntries"], 2);
    assert_eq!(status["currentBranch"], "main");
    assert_eq!(status["hasMoreEntries"], true);
    assert_eq!(status["stagedCount"], 1);
    assert_eq!(status["unstagedCount"], 1);
    assert_eq!(status["untrackedCount"], 1);
    assert_eq!(status["entries"][0]["indexStatus"], "A");
    assert_eq!(status["entries"][0]["workTreeStatus"], "M");
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn command_launch_requires_trust_and_opt_in() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let roots = [temp.path().to_owned()];
    let tool = "execute_terminal_command";
    for profile in [Profile::ReadOnly, Profile::Development] {
        let e = Engine::new(
            &roots,
            Config {
                profile,
                ..Config::default()
            },
        )?;
        assert!(!e.exposed(tool));
        assert!(
            e.call(
                "execute_tool",
                json!({"command":"execute_terminal_command --command 'touch x'"}),
                Default::default()
            )
            .await
            .is_err()
        );
    }
    assert!(!temp.path().join("x").exists());
    let e = Engine::new(
        &roots,
        Config {
            profile: Profile::Development,
            allow_shell: true,
            ..Config::default()
        },
    )?;
    let output=e.call(tool,json!({"command":"printf 'one\\ntwo\\nthree\\nfour'; exit 3","executeInShell":true,"maxLinesCount":3,"truncateMode":"END"}),Default::default()).await?;
    assert_eq!(output["command_exit_code"], 3);
    assert_eq!(
        output["command_output"],
        "<<<...content truncated...>>>\nthree\nfour"
    );
    let timeout = e
        .call(
            tool,
            json!({"command":"sleep 2","timeout":100}),
            Default::default(),
        )
        .await?;
    assert_eq!(timeout["is_timed_out"], true);
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn direct_terminal_arguments_and_merged_output_match_the_idea_process() -> Result<()> {
    let root = tempfile::tempdir()?;
    let engine = Engine::new(
        &[root.path().to_owned()],
        Config {
            profile: Profile::Development,
            allow_shell: true,
            ..Default::default()
        },
    )?;
    let call = |args| engine.call("execute_terminal_command", args, Default::default());
    for (args, expected) in [
        (r#""hello world" next"#, "[hello world][next]"),
        ("'hello world' next", "['hello][world'][next]"),
        (r"hello\ world next", r"[hello\][world][next]"),
        (r#""" two"#, "[][two]"),
        (r#""unmatched value"#, "[unmatched value]"),
        (r#""x\"y" one"#, "[x\"y][one]"),
        (r#"--foo="1 2" end"#, "[--foo=1 2][end]"),
        (r"a\b c\d", r"[a\b][c\d]"),
        ("$HOME | &", "[$HOME][|][&]"),
    ] {
        let response = call(json!({"command":format!("printf [%s] {args}")})).await?;
        assert_eq!(
            response,
            json!({"command_exit_code":0,"command_output":expected}),
            "{args}"
        );
    }
    let response = call(json!({
        "command":r"printf 'hello\r\n'; printf 'err' >&2; printf 'out\rby'; exit 3",
        "executeInShell":true
    }))
    .await?;
    assert_eq!(
        response,
        json!({"command_exit_code":3,"command_output":"hello\nerrout\rby"})
    );
    assert_eq!(
        call(json!({"command":" "})).await.unwrap_err().to_string(),
        "Can't execute command line '<null>': Executable is not specified"
    );
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn strict_terminal_limits_lines_and_utf16_units_even_with_unlimited_rows() -> Result<()> {
    let root = tempfile::tempdir()?;
    let engine = Engine::new(
        &[root.path().to_owned()],
        Config {
            profile: Profile::Development,
            allow_shell: true,
            ..Default::default()
        },
    )?;
    let call = |args| engine.call("execute_terminal_command", args, Default::default());
    for n in [-1, 0, 1, 2] {
        let err = call(json!({"command":"touch invalid","maxLinesCount":n,"truncateMode":"NONE"}))
            .await
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "MCP tool call has been failed: maxLinesCount must be greater than 2"
        );
    }
    assert!(!root.path().join("invalid").exists());
    const MARKER: &str = "<<<...content truncated...>>>";
    for (n, mode, expected) in [
        (3, "MIDDLE", format!("1\n{MARKER}")),
        (4, "MIDDLE", format!("1\n2\n{MARKER}\n6")),
        (5, "MIDDLE", format!("1\n2\n{MARKER}\n6")),
        (3, "END", format!("{MARKER}\n5\n6")),
        (3, "START", format!("1\n2\n{MARKER}")),
        (3, "NONE", "1\n2\n3\n4\n5\n6".to_owned()),
    ] {
        let response = call(json!({"command":r"printf 1\n2\n3\n4\n5\n6",
            "maxLinesCount":n, "truncateMode":mode}))
        .await?;
        assert_eq!(response["command_output"], expected);
    }
    let response = call(json!({"command":"printf %065534d🌏x 0","truncateMode":"NONE"})).await?;
    let output = response["command_output"].as_str().unwrap();
    assert_eq!(output.encode_utf16().count(), 65_536 + MARKER.len());
    assert!(output.ends_with(&format!("🌏{MARKER}")));
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn terminal_preserves_nonbreaking_spaces_and_redacts_launch_arguments() -> Result<()> {
    let root = tempfile::tempdir()?;
    let canonical_root = rivo_core::canonical_path(root.path())?;
    let engine = Engine::new(
        &[root.path().to_owned()],
        Config {
            profile: Profile::Development,
            allow_shell: true,
            ..Default::default()
        },
    )?;
    let call = |args| engine.call("execute_terminal_command", args, Default::default());
    let response =
        call(json!({"command":"printf [%s] a\u{00a0}b\u{2003}c\u{001e}d\u{202f}e"})).await?;
    assert_eq!(response["command_output"], "[a\u{00a0}b][c][d\u{202f}e]");
    let empty = call(json!({"command":"\"\""})).await.unwrap_err();
    assert_eq!(
        empty.to_string(),
        "Can't execute command line '\"\"': Executable is not specified"
    );
    for suffix in ["", " --token sample-private-value"] {
        let err = call(json!({"command":format!("rivo-no-this-command{suffix}")}))
            .await
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            format!(
                "Can't execute command line 'rivo-no-this-command': Cannot run program \"rivo-no-this-command\" (in directory \"{}\"): Exec failed, error: 2 (No such file or directory) ",
                canonical_root.display()
            )
        );
        assert!(!format!("{err:#}").contains("sample-private-value"));
    }
    Ok(())
}
