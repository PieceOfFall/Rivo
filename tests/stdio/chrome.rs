//! Location discovery must not start a browser, read a profile or execute
//! any pathname being inspected. All fixtures and environment are isolated.
use super::{Client, Command, Result, json};
use std::{env, fs, os::unix::fs::PermissionsExt, path::Path};

fn client(root: &Path, configured: Option<&Path>) -> Result<Client> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rivo"));
    cmd.current_dir(root)
        .env_remove("RIVO_CHROME_CLI")
        .env("HOME", root.join("home"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("RIVO_CACHE_DIR", root.join("cache"))
        .env(
            "PATH",
            env::join_paths([root.join("stale"), root.join("bin")])?,
        );
    if let Some(path) = configured {
        cmd.env("RIVO_CHROME_CLI", path);
    }
    Client::start(root, &["--profile", "development"], cmd)
}

#[test]
fn discovery_skips_unusable_defaults_and_reports_invalid_explicit_overrides() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let cli = root.join("bin/chrome-devtools");
    let shadow = root.join("stale/chrome-devtools");
    let data_base = if cfg!(target_os = "macos") {
        root.join("home/Library/Application Support")
    } else {
        root.join("data")
    };
    let installed = data_base.join("rivo/toolchains/chrome/node_modules/.bin/chrome-devtools");
    for entry in [&cli, &shadow, &installed] {
        fs::create_dir_all(entry.parent().unwrap())?;
        fs::write(entry, "#!/bin/sh\n: > invoked\nexit 19\n")?;
        fs::set_permissions(entry, fs::Permissions::from_mode(0o600))?;
    }
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700))?;
    let command = "get_chrome_connect_cli";
    let mut mcp = client(root, None)?;
    let picked = mcp.call(2, command, json!({}))?;
    assert_eq!(
        picked["structuredContent"]["executable"],
        json!(cli),
        "{picked}"
    );
    fs::set_permissions(&installed, fs::Permissions::from_mode(0o700))?;
    let chosen = mcp.call(3, command, json!({}))?;
    assert_eq!(
        chosen["structuredContent"]["executable"],
        json!(installed),
        "{chosen}"
    );
    let err = client(root, Some(&shadow))?.call(2, command, json!({}))?;
    assert_eq!(err["isError"], true, "{err}");
    let override_result = client(root, Some(&cli))?.call(2, command, json!({}))?;
    assert_eq!(
        override_result["structuredContent"]["executable"],
        json!(cli),
        "{override_result}"
    );
    assert!(!root.join("invoked").exists());
    Ok(())
}
