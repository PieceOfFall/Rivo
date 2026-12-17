//! Implicit java.lang imports in attached source use the language level
//! of its class files. The SDK in the project can be newer than that.
use super::{Command, Config, Engine, Path, Result, fs, json, positions, search};

const TYPES: &[(&str, u16)] = &[
    ("Module", 9),
    ("ModuleLayer", 9),
    ("ProcessHandle", 9),
    ("Record", 16),
    ("WrongThreadException", 19),
    ("MatchException", 21),
    ("ScopedValue", 22),
    ("String", 1),
    ("Directive", u16::MAX),
];

fn install(home: &Path, root: &Path, release: u16) -> Result<()> {
    let work = tempfile::tempdir()?;
    let src = work.path().join("src");
    let bin = work.path().join("classes");
    fs::create_dir_all(src.join("lattice"))?;
    fs::create_dir_all(src.join("parcel"))?;
    fs::create_dir(&bin)?;
    fs::create_dir(root.join("lib"))?;
    let mut flag = String::from("package lattice; public class Flag {");
    let mut packet =
        String::from("package parcel;\nimport lattice.Flag.*;\npublic class Packet {\n");
    for &(ty, _) in TYPES {
        flag.push_str(&format!("public static class {ty} {{}} "));
        packet.push_str(&format!(
            "  public void observeImported{ty}(lattice.Flag.{ty} arg) {{}}\n"
        ));
    }
    flag.push('}');
    packet.push_str("}\n");
    fs::write(src.join("lattice/Flag.java"), flag)?;
    fs::write(src.join("parcel/Packet.java"), &packet)?;
    let mut compiler = Command::new(home.join("bin/javac"));
    if !home.join("jre/lib/rt.jar").is_file() {
        compiler.arg("--release").arg(release.to_string());
    }
    assert!(
        compiler
            .current_dir(&src)
            .args(["-proc:none", "-d"])
            .arg(&bin)
            .args(["lattice/Flag.java", "parcel/Packet.java"])
            .status()?
            .success()
    );
    fs::write(
        src.join("parcel/Packet.java"),
        packet.replace("(lattice.Flag.", "("),
    )?;
    for (dir, name) in [(src, "mirrors-sources.jar"), (bin, "mirrors.jar")] {
        assert!(
            Command::new(home.join("bin/jar"))
                .current_dir(dir)
                .arg("cf")
                .arg(root.join("lib").join(name))
                .args(["lattice", "parcel"])
                .status()?
                .success()
        );
    }
    Ok(())
}

#[tokio::test]
async fn the_binary_release_controls_implicit_imports_in_source_attachments() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let Some(sdk) = rivo_toolchain::jdk::major(&home) else {
        return Ok(());
    };
    let mut failures = Vec::new();
    for release in [8, sdk]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
    {
        let root = tempfile::tempdir()?;
        install(&home, root.path(), release)?;
        let e = Engine::new(&[root.path().into()], Config::default())?;
        for (i, &(name, from)) in TYPES.iter().enumerate() {
            let member = format!("observeImported{name}");
            let (path, position) = if release >= from {
                let file = "lib/mirrors.jar!/parcel/Packet.class";
                (file, file.to_owned())
            } else {
                let file = "lib/mirrors-sources.jar!/parcel/Packet.java";
                (file, format!("{file}:{}", i + 4))
            };
            let results = positions(&search(&e, &member, 1).await?);
            if results != [position.clone()] {
                failures.push(format!(
                    "JDK {sdk} target {release} {member}: {results:?} expected {position}"
                ));
            }
            let q = format!("parcel.Packet.{member}({name})");
            let reply = e
                .call(
                    "analyze_calls",
                    json!({"symbolFqn":q,"depth":0,"analysisKind":"OUTGOING_CALLS"}),
                    Default::default(),
                )
                .await?;
            let expected = format!("└─ + {member}({name}) [filePath=\"{path}\", treePath=[]]");
            if reply != expected {
                failures.push(format!(
                    "JDK {sdk} target {release} {q}: {reply} expected {expected}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}
