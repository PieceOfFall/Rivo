//! Five versions of the same declaration differ in their parameter
//! metadata, source availability and erasure. Exercise both providers
//! using the same dependencies and include a secondary top-level class.
use super::{Command, Config, Engine, Path, Result, fs, json, positions, search};

const SOURCE: &str = r#"package PACK;
public class Atlas {
    public void auditRemoteKeeper(int storedNumber) {}
    public void auditRemoteOrigin(String storedName) {}
}
class Pin {
    public void auditRemoteExtra(String storedValue) {}
}
"#;

fn install(home: &Path, root: &Path, source_file: bool) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let src = temp.path().join("src");
    let classes = temp.path().join("classes");
    fs::create_dir(&classes)?;
    fs::create_dir(root.join("lib"))?;
    for (flag, packages) in [
        ("-g:source,lines", &["amber", "zinc", "graphite"][..]),
        ("-g", &["bronze"][..]),
        ("-parameters", &["copper"][..]),
    ] {
        let mut compiler = Command::new(home.join("bin/javac"));
        if !home.join("jre/lib/rt.jar").is_file() {
            compiler.args(["--release", "8"]);
        }
        compiler.args(["-proc:none", "-d"]).arg(&classes);
        match (source_file, flag) {
            (true, _) => compiler.arg(flag),
            (false, "-g") => compiler.arg("-g:vars"),
            (false, "-parameters") => compiler.args([flag, "-g:none"]),
            (false, _) => compiler.arg("-g:none"),
        };
        for package in packages {
            let dir = src.join(package);
            fs::create_dir_all(&dir)?;
            let file = dir.join("Atlas.java");
            fs::write(&file, SOURCE.replace("PACK", package))?;
            compiler.arg(file);
        }
        assert!(compiler.status()?.success());
    }
    for package in ["amber", "bronze", "copper", "zinc"] {
        let file = src.join(package).join("Atlas.java");
        let mut text = fs::read_to_string(&file)?.replace("stored", "changed");
        if package == "amber" {
            text = text.replace("Origin(String", "Origin(long");
        }
        fs::write(file, text)?;
    }
    for (dir, jar) in [(classes, "atlas.jar"), (src, "atlas-sources.jar")] {
        let mut command = Command::new(home.join("bin/jar"));
        command
            .current_dir(dir)
            .arg("cf")
            .arg(root.join("lib").join(jar))
            .args(["amber", "bronze", "copper", "zinc"]);
        if jar == "atlas.jar" {
            command.arg("graphite");
        }
        assert!(command.status()?.success());
    }
    Ok(())
}

#[tokio::test]
async fn each_compiled_method_ranks_and_names_parameters_using_its_own_mirror() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    install(&home, root.path(), true)?;
    let e = Engine::new(&[root.path().into()], Config::default())?;
    let mut errors = Vec::new();
    for (suffix, ty, owner, line, expected) in [
        (
            "Keeper",
            "int",
            "Atlas",
            3,
            [
                ("amber", "changedNumber"),
                ("bronze", "storedNumber"),
                ("copper", "storedNumber"),
                ("zinc", "changedNumber"),
                ("graphite", "i"),
            ],
        ),
        (
            "Origin",
            "String",
            "Atlas",
            4,
            [
                ("bronze", "storedName"),
                ("copper", "storedName"),
                ("zinc", "changedName"),
                ("amber", "s"),
                ("graphite", "s"),
            ],
        ),
        (
            "Extra",
            "String",
            "Pin",
            7,
            [
                ("amber", "changedValue"),
                ("bronze", "storedValue"),
                ("copper", "storedValue"),
                ("zinc", "changedValue"),
                ("graphite", "s"),
            ],
        ),
    ] {
        let member = format!("auditRemote{suffix}");
        let actual = positions(&search(&e, &member, 10).await?);
        let paths = expected.map(|(pkg, _)| {
            if pkg == "graphite" || (pkg == "amber" && suffix == "Origin") {
                format!("lib/atlas.jar!/{pkg}/{owner}.class")
            } else {
                format!("lib/atlas-sources.jar!/{pkg}/Atlas.java:{line}")
            }
        });
        assert_eq!(actual, paths, "{member}");
        for q in [member.clone(), format!("amber.{owner}.{member}({ty})")] {
            let args = json!({"symbolFqn":q,"depth":0,"analysisKind":"OUTGOING_CALLS"});
            let answer = e
                .call("analyze_calls", args, Default::default())
                .await
                .unwrap_err()
                .to_string();
            let labels = answer
                .lines()
                .filter(|s| s.starts_with("- "))
                .collect::<Vec<_>>();
            let mut sorted = expected;
            if q.contains('.') {
                sorted.sort_by_key(|(pkg, _)| *pkg != "amber");
            }
            let wanted = sorted.map(|(pkg, param)| {
                format!("- {member}({ty} {param}): void of class {pkg}.{owner} ({member}({ty}))")
            });
            if labels != wanted {
                errors.push(format!("{q} {labels:?} != {wanted:?}"));
            }
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

#[tokio::test]
async fn without_source_file_only_the_inferred_java_filename_can_match() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    install(&home, root.path(), false)?;
    let e = Engine::new(&[root.path().into()], Config::default())?;
    let files = positions(&search(&e, "auditRemoteKeeper", 10).await?);
    assert_eq!(
        files,
        [
            "lib/atlas-sources.jar!/amber/Atlas.java:3",
            "lib/atlas-sources.jar!/bronze/Atlas.java:3",
            "lib/atlas-sources.jar!/copper/Atlas.java:3",
            "lib/atlas-sources.jar!/zinc/Atlas.java:3",
            "lib/atlas.jar!/graphite/Atlas.class",
        ]
    );
    let files = positions(&search(&e, "auditRemoteExtra", 10).await?);
    assert_eq!(
        files,
        ["amber", "bronze", "copper", "graphite", "zinc"]
            .map(|pkg| format!("lib/atlas.jar!/{pkg}/Pin.class"))
    );
    Ok(())
}
