//! Locate the optional Chrome DevTools CLI. Do not launch a browser, probe
//! browser sessions, inspect profiles or read any browsing data.
use anyhow::{Context, Result, ensure};
use directories::BaseDirs;
use std::{
    env,
    path::{Path, PathBuf},
};

fn executable_file(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn executable() -> Result<PathBuf> {
    let command = if cfg!(windows) {
        "chrome-devtools.cmd"
    } else {
        "chrome-devtools"
    };
    let configured = env::var_os("RIVO_CHROME_CLI").map(PathBuf::from);
    let installed = BaseDirs::new().map(|dirs| {
        dirs.data_local_dir()
            .join("rivo/toolchains/chrome/node_modules/.bin")
            .join(command)
    });
    let path = configured
        .or_else(|| installed.filter(|p| executable_file(p)))
        .or_else(|| {
            env::split_paths(&env::var_os("PATH")?)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(command))
                .find(|p| executable_file(p))
        })
        .context(
            "Install chrome-devtools-mcp or set RIVO_CHROME_CLI to the chrome-devtools executable",
        )?;
    ensure!(
        path.is_absolute() && path.is_file(),
        "Expected an absolute path to chrome-devtools"
    );
    ensure!(executable_file(&path), "chrome-devtools is not executable");
    Ok(path)
}

pub fn candidates() -> Result<Vec<PathBuf>> {
    let dirs = BaseDirs::new().context("Cannot determine platform configuration directory")?;
    let mut candidates = vec![];
    if let Some(user) = env::var_os("RIVO_CHROME_USER_DATA_DIR").map(PathBuf::from) {
        ensure!(
            user.is_absolute(),
            "Expected an absolute RIVO_CHROME_USER_DATA_DIR"
        );
        candidates.push(user);
    }
    #[cfg(target_os = "windows")]
    let (base, names) = (
        dirs.data_local_dir(),
        [
            "Google/Chrome/User Data",
            "Google/Chrome Beta/User Data",
            "Chromium/User Data",
            "Microsoft/Edge/User Data",
            "BraveSoftware/Brave-Browser/User Data",
        ],
    );
    #[cfg(target_os = "macos")]
    let (base, names) = (
        dirs.data_dir(),
        [
            "Google/Chrome",
            "Google/Chrome Beta",
            "Chromium",
            "Microsoft Edge",
            "BraveSoftware/Brave-Browser",
        ],
    );
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let (base, names) = (
        dirs.config_dir(),
        [
            "google-chrome",
            "google-chrome-beta",
            "chromium",
            "microsoft-edge",
            "BraveSoftware/Brave-Browser",
        ],
    );
    for name in names {
        let path = base.join(name);
        if !candidates.contains(&path) {
            candidates.push(path)
        }
    }
    Ok(candidates)
}
