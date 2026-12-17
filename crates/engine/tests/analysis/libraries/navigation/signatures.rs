//! Source attachments may lag behind binaries. The two navigation tools
//! must resolve parameter types in context before choosing the source.
use super::{Command, Config, Engine, Path, Result, fs, json, positions, search};

fn install(home: &Path, root: &Path) -> Result<()> {
    let work = tempfile::tempdir()?;
    let source = work.path().join("source");
    let classes = work.path().join("classes");
    fs::create_dir(&classes)?;
    fs::create_dir(root.join("lib"))?;
    let inputs = [
        (
            "lattice/Outer.java",
            r#"package lattice;
public class Outer { public static class Link {} public static class Group<T> {} }
"#,
        ),
        (
            "lattice/Flag.java",
            r#"package lattice;
public class Flag { public static class Record {} }
"#,
        ),
        (
            "parcel/Origin.java",
            r#"package parcel;
public class Origin { public static class Link {} }
"#,
        ),
        (
            "parcel/Packet.java",
            r#"package parcel;
import lattice.Outer;
import lattice.Flag.*;
public class Packet {
    public static class Local { public static class Link {} }
    public static class String {}
    public void queryPacketMember(Outer.Link x) {}
    public void queryPacketRelative(Origin.Link[] item) {}
    public void queryPacketCanonical(lattice.Outer.Link value) {}
    public void queryPacketVarargs(Outer.Link... items) {}
    public void queryPacketQualified(Outer.Group<java.lang.String> x) {}
    public void queryPacketLexical(Local.Link v) {}
    public void queryPacketShadow(String v) {}
    public void queryPacketShadow(java.lang.String v) {}
    public void queryPacketOnDemand(Record v) {}
    public <T extends Outer.Link> void queryPacketBound(T[] values) {}
    public <T extends Outer.Link, U extends T> void queryPacketMany(U a) {}
    public void queryPacketLost(Outer.Link x) {}
    public void queryPacketChanged(java.lang.String x) {}
    public void queryPacketAlias(java.lang.String x) {}
}
"#,
        ),
        (
            "parcel/Fallback.java",
            r#"package parcel;
import lattice.Outer.Link;
class Fallback extends Packet {
    void queryPacketImported(Link x) {}
    void queryPacketParent(Local.Link x) {}
    void queryPacketInner(Link[] x) {}
}
"#,
        ),
    ];
    for (name, text) in &inputs {
        let path = source.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, text)?;
    }
    let mut compiler = Command::new(home.join("bin/javac"));
    if !home.join("jre/lib/rt.jar").is_file() {
        compiler.args(["--release", "8"]);
    }
    let run = compiler
        .current_dir(&source)
        .args(["-proc:none", "-encoding", "UTF-8", "-d"])
        .arg(&classes)
        .args(inputs.iter().map(|(name, _)| name))
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let mirror = source.join("parcel/Packet.java");
    fs::write(
        &mirror,
        fs::read_to_string(&mirror)?
            .replace("Lost(Outer.Link", "Lost(Origin.Link")
            .replace("Changed(java.lang.String", "Changed(String")
            .replace("Alias(java.lang.String", "Alias(Typo"),
    )?;
    for dir in ["parcel", "lattice"] {
        for (path, suffix) in [(&classes, ""), (&source, "-sources")] {
            let archive = root.join("lib").join(format!("{dir}{suffix}.jar"));
            let run = Command::new(home.join("bin/jar"))
                .current_dir(path)
                .arg("cf")
                .arg(archive)
                .arg(dir)
                .output()?;
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn search_requires_the_same_erased_parameter_type_in_the_source_attachment() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let app = tempfile::tempdir()?;
    install(&home, app.path())?;
    let e = Engine::new(&[app.path().into()], Config::default())?;
    let mut differences = Vec::new();
    for (suffix, file, lines) in [
        ("Member", "Packet", vec![7]),
        ("Relative", "Packet", vec![8]),
        ("Canonical", "Packet", vec![9]),
        ("Varargs", "Packet", vec![10]),
        ("Qualified", "Packet", vec![11]),
        ("Lexical", "Packet", vec![12]),
        ("Shadow", "Packet", vec![13, 14]),
        ("OnDemand", "Packet", vec![15]),
        ("Bound", "Packet", vec![16]),
        ("Many", "Packet", vec![17]),
        ("Lost", "Packet", vec![]),
        ("Changed", "Packet", vec![]),
        ("Alias", "Packet", vec![]),
        ("Imported", "Fallback", vec![4]),
        ("Parent", "Fallback", vec![5]),
        ("Inner", "Fallback", vec![6]),
    ] {
        let q = format!("queryPacket{suffix}");
        let result = search(&e, &q, 10).await?;
        let mut actual = positions(&result);
        actual.sort();
        let expected = if lines.is_empty() {
            vec![format!("lib/parcel.jar!/parcel/{file}.class")]
        } else {
            lines
                .into_iter()
                .map(|n| format!("lib/parcel-sources.jar!/parcel/{file}.java:{n}"))
                .collect()
        };
        if actual != expected {
            differences.push((q, actual, expected));
        }
    }
    assert!(differences.is_empty(), "{differences:#?}");
    Ok(())
}

#[tokio::test]
async fn calls_choose_the_binary_if_the_attached_method_no_longer_matches() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let app = tempfile::tempdir()?;
    install(&home, app.path())?;
    let e = Engine::new(&[app.path().into()], Config::default())?;
    for (ty, suffix, query, display, attached) in [
        ("Packet", "Member", "Outer.Link", "Link", true),
        ("Packet", "Member", "Link", "Link", true),
        ("Packet", "Changed", "java.lang.String", "String", false),
        ("Packet", "Lost", "lattice.Outer.Link", "Link", false),
        ("Packet", "Alias", "java.lang.String", "String", false),
        ("Fallback", "Inner", "Link[]", "Link[]", true),
        ("Fallback", "Parent", "Local.Link", "Link", true),
    ] {
        let member = format!("queryPacket{suffix}");
        let q = format!("parcel.{ty}.{member}({query})");
        let reply = e
            .call(
                "analyze_calls",
                json!({"symbolFqn":q,"depth":0,"analysisKind":"OUTGOING_CALLS"}),
                Default::default(),
            )
            .await?;
        let path = if attached {
            format!("lib/parcel-sources.jar!/parcel/{ty}.java")
        } else {
            format!("lib/parcel.jar!/parcel/{ty}.class")
        };
        assert_eq!(
            reply,
            json!(format!(
                "└─ + {member}({display}) [filePath=\"{path}\", treePath=[]]"
            )),
            "{q}"
        );
    }
    Ok(())
}
