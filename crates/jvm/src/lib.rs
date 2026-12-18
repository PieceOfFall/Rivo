//! Start exactly one VM in a short-lived worker. The parent never loads
//! libjvm and can cancel or time-limit the entire worker process group.
use anyhow::{Context, Result, ensure};
use jni::{Env, InitArgsBuilder, JNIVersion, JavaVM};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// The launcher normally expands classpath wildcards. The invocation API
/// doesn't, so preserve directory precedence and sort each directory.
pub fn jars(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut jars = vec![];
    for entry in fs::read_dir(dir).with_context(|| format!("Read {}", dir.display()))? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("jar"))
            && path.is_file()
        {
            jars.push(path);
        }
    }
    jars.sort_unstable();
    Ok(jars)
}

fn find_libjvm(jdk: &Path) -> Option<PathBuf> {
    let file = format!("{}jvm{}", env::consts::DLL_PREFIX, env::consts::DLL_SUFFIX);
    let base = if cfg!(windows) { "bin" } else { "lib" };
    let mut candidates = vec![
        jdk.join(base).join("server").join(&file),
        jdk.join("jre").join(base).join("server").join(&file),
    ];
    #[cfg(target_os = "linux")]
    for arch in ["amd64", "aarch64"] {
        candidates.push(jdk.join("jre/lib").join(arch).join("server").join(&file));
    }
    candidates.push(jdk.join(base).join("client").join(&file));
    candidates
        .into_iter()
        .find(|path| path.is_absolute() && path.is_file())
}

pub fn run<T>(
    jdk: &Path,
    classpath: &[PathBuf],
    options: &[&str],
    task: impl FnOnce(&mut Env) -> Result<T>,
) -> Result<T> {
    let lib = find_libjvm(jdk).with_context(|| {
        format!(
            "Missing JVM library under {}",
            jdk.join(if cfg!(windows) { "bin" } else { "lib" })
                .join("server")
                .display()
        )
    })?;
    ensure!(
        !classpath.is_empty()
            && classpath
                .iter()
                .all(|path| path.is_absolute() && path.exists()),
        "Expected an absolute tool classpath"
    );
    let cp = env::join_paths(classpath)?;
    let cp = cp.to_str().context("Non-UTF-8 JVM classpath")?;
    let mut args = InitArgsBuilder::new()
        .version(JNIVersion::V1_8)
        .option("-Djava.awt.headless=true")
        .option("-Dfile.encoding=UTF-8")
        .option("-XX:ActiveProcessorCount=2")
        .option(format!("-Djava.class.path={cp}"));
    for option in options {
        args = args.option(*option);
    }
    let vm = JavaVM::with_libjvm(args.build()?, || Ok(lib))?;
    vm.attach_current_thread(|env| {
        let result = task(env);
        if env.exception_check() {
            env.exception_describe();
            env.exception_clear();
            return result.and_then(|_| anyhow::bail!("Unhandled error in JVM tool"));
        }
        result
    })
}
