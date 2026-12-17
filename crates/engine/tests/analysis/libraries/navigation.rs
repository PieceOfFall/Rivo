//! Compare the two IDEA providers after mapping to navigation locations.
//! Sources live outside the project until they are added as attachments.
mod language_level;
mod parameter_names;
mod signatures;
use super::{Command, Config, Engine, Result, fs, json};
use serde_json::Value;
use std::path::Path;

fn build(home: &Path, project: &Path, mirror: bool, mismatch: bool) -> Result<()> {
    let build = tempfile::tempdir()?;
    let src = build.path().join("src");
    let classes = build.path().join("classes");
    fs::create_dir(&classes)?;
    fs::create_dir(project.join("lib"))?;
    for package in ["app.local", "data.binary", "zipped.read", "com.sun.example"] {
        let root = if package == "app.local" {
            project
        } else {
            &src
        };
        let dir = root.join(package.replace('.', "/"));
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("WeaveCandidate.java"),
            format!(
                "package {package};\npublic class WeaveCandidate {{\n    public int weaveAnswer;\n    public void weaveReceipt(int count) {{}}\n    public static void weaveMarker() {{}}\n}}\n"
            ),
        )?;
    }
    let nesting = include_str!(
        "../../../../../tests/fixtures/navigation/reference/nesting/WidgetManager.java"
    );
    fs::create_dir(src.join("nesting"))?;
    fs::write(src.join("nesting/WidgetManager.java"), nesting)?;
    let mut compiler = Command::new(home.join("bin/javac"));
    if !home.join("jre/lib/rt.jar").is_file() {
        compiler.args(["--release", "8"]);
    }
    let run = compiler
        .current_dir(&src)
        .args(["-proc:none", "-parameters", "-encoding", "UTF-8", "-d"])
        .arg(&classes)
        .args([
            "data/binary/WeaveCandidate.java",
            "zipped/read/WeaveCandidate.java",
            "com/sun/example/WeaveCandidate.java",
            "nesting/WidgetManager.java",
        ])
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let archive = |dir: &Path, name: &str, paths: &[&str]| -> Result<()> {
        let out = Command::new(home.join("bin/jar"))
            .current_dir(dir)
            .arg("cf")
            .arg(project.join("lib").join(name))
            .args(paths)
            .output()?;
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(())
    };
    archive(&classes, "demo.jar", &["data", "zipped", "com", "nesting"])?;
    if mismatch {
        fs::write(
            src.join("nesting/WidgetManager.java"),
            nesting
                .replace("startWidget(int", "startWidget(long")
                .replace("linkWorker", "movedWorker"),
        )?;
    }
    let mut paths = vec!["zipped", "com"];
    if mirror {
        paths.push("nesting");
    }
    archive(&src, "demo-sources.jar", &paths)
}

async fn search(e: &std::sync::Arc<Engine>, q: &str, limit: usize) -> Result<Value> {
    e.call(
        "search_symbol",
        json!({"q":q,"include_external":true,"limit":limit}),
        Default::default(),
    )
    .await
}

fn positions(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let path = item["filePath"].as_str().unwrap();
            if let Some(line) = item["startLine"].as_i64() {
                format!("{path}:{line}")
            } else {
                path.to_owned()
            }
        })
        .collect()
}

#[tokio::test]
async fn classes_and_members_merge_by_proximity_before_the_page_boundary() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    build(&home, root.path(), true, false)?;
    let e = Engine::new(&[root.path().into()], Config::default())?;
    let empty = tempfile::tempdir()?;
    let platform = Engine::new(&[empty.path().into()], Config::default())?;
    let a = "app/local/WeaveCandidate.java";
    let b = "lib/demo.jar!/data/binary/WeaveCandidate.class";
    let c = "lib/demo-sources.jar!/com/sun/example/WeaveCandidate.java";
    let z = "lib/demo-sources.jar!/zipped/read/WeaveCandidate.java";
    let classes = [
        format!("{z}:2"),
        b.to_owned(),
        format!("{a}:2"),
        format!("{c}:2"),
    ];
    let method = [
        format!("{c}:4"),
        format!("{z}:4"),
        b.to_owned(),
        format!("{a}:4"),
    ];
    for (queries, expected) in [
        (
            &[
                "WeaveCandidate",
                "WCand",
                "*WeaveCandidate",
                "@WeaveCandidate",
            ][..],
            classes,
        ),
        (
            &[
                "weaveReceipt",
                "WCand.wRec",
                "wea*Rec",
                "WeaveCandidate#weaveReceipt",
            ][..],
            method,
        ),
    ] {
        for &q in queries {
            let mut items = expected.to_vec();
            // The SDK contributes real matches to these two patterns.
            // Establish their version-specific locations on an isolated
            // project and verify the complete merged page below.
            if matches!(q, "WCand" | "wea*Rec") {
                let mut sdk = positions(&search(&platform, q, 10).await?);
                if home.join("jre/lib/rt.jar").is_file() {
                    assert!(sdk.is_empty(), "{q} {sdk:?}");
                } else if matches!(rivo_toolchain::jdk::major(&home), Some(21 | 25))
                    && home.join("lib/src.zip").is_file()
                {
                    let files = if q == "WCand" {
                        &["AttrRecover.java"][..]
                    } else {
                        &[
                            "AuxWeakExternalRecord.java",
                            "COFFFileParser.java",
                            "COFFFileParser.java",
                            "COFFSymbol.java",
                        ][..]
                    };
                    assert_eq!(sdk.len(), files.len(), "{q} {sdk:?}");
                    for (path, file) in sdk.iter().zip(files) {
                        assert!(path.contains(&format!("/{file}:")), "{q} {path}");
                    }
                }
                if q == "wea*Rec" {
                    let types = sdk.len().min(2);
                    items.splice(..0, sdk.drain(..types));
                }
                items.extend(sdk);
            }
            let all = search(&e, q, items.len() + 1).await?;
            assert_eq!(positions(&all), items, "{q}");
            assert!(all.get("more").is_none(), "{q} {all}");
            for limit in [1, 2, 4, items.len()] {
                let response = search(&e, q, limit).await?;
                assert_eq!(positions(&response), &items[..limit], "{q} {limit}");
                assert_eq!(response["more"], true);
            }
        }
    }
    let multiple = positions(&search(&e, "WeaveCandidate.weave*", 30).await?);
    assert_eq!(multiple.len(), 10, "{multiple:?}");
    assert_eq!(multiple.iter().filter(|p| *p == b).count(), 1);
    assert_eq!(multiple.first(), Some(&format!("{c}:3")));
    for path in ["!app/**", "**/WeaveCandidate.class", "lib/**"] {
        let v = e
            .call(
                "search_symbol",
                json!({"q":"weaveReceipt","include_external":true,"paths":[path]}),
                Default::default(),
            )
            .await?;
        assert_eq!(v, json!({"items":[]}), "{path}");
    }
    Ok(())
}

#[tokio::test]
async fn separate_binary_and_mirror_identity_for_nested_and_local_symbols() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let class = "lib/demo.jar!/nesting/WidgetManager.class";
    let mode = "lib/demo.jar!/nesting/ModeFlag.class";
    let unit = "lib/demo-sources.jar!/nesting/WidgetManager.java";
    for (mirror, mismatch) in [(false, false), (true, false), (true, true)] {
        let root = tempfile::tempdir()?;
        build(&home, root.path(), mirror, mismatch)?;
        let e = Engine::new(&[root.path().into()], Config::default())?;
        let source = |line: u32| {
            if mirror {
                format!("{unit}:{line}")
            } else {
                class.into()
            }
        };
        let attached = mirror && !mismatch;
        for (q, expected) in [
            ("WidgetManager$Emitter", vec![source(34)]),
            ("LumenWorker", vec![class.into()]),
            (
                "startWidget",
                vec![if attached { source(8) } else { class.into() }],
            ),
            ("outerAnchor", vec![source(12)]),
            ("enumOnlyMarker", vec![mode.into()]),
            (
                "visitWidget",
                vec![if mirror {
                    source(4)
                } else {
                    "lib/demo.jar!/nesting/LocalContract.class".into()
                }],
            ),
            (
                "linkWorker",
                if attached {
                    vec![source(46), source(36), class.into()]
                } else {
                    vec![class.into(), mode.into()]
                },
            ),
            ("movedWorker", vec![]),
        ] {
            let actual = search(&e, q, 12).await?;
            assert_eq!(
                positions(&actual),
                expected,
                "{q} mirror={mirror} mismatch={mismatch}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn call_target_combines_qualified_and_short_lookup_across_attachments() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    build(&home, root.path(), true, false)?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let a = "app.local.WeaveCandidate.weaveReceipt(int)";
    let c = "com.sun.example.WeaveCandidate.weaveReceipt(int)";
    let z = "zipped.read.WeaveCandidate.weaveReceipt(int)";
    let b = "data.binary.WeaveCandidate.weaveReceipt(int)";
    for (name, signatures) in [
        ("app.local.WeaveCandidate.weaveReceipt", [a, c, z, b]),
        (a, [a, c, z, b]),
        ("app.local.WeaveCandidate#weaveReceipt(int)", [a, c, z, b]),
        ("weaveReceipt", [c, z, b, a]),
    ] {
        let args =
            json!({"symbolFqn":name, "analysisKind":"OUTGOING_CALLS", "depth":0, "timeout":60000});
        let error = engine
            .call("analyze_calls", args, Default::default())
            .await
            .unwrap_err()
            .to_string();
        let candidates = error
            .lines()
            .filter_map(|line| line.strip_prefix("  symbolFqn: "))
            .collect::<Vec<_>>();
        assert_eq!(candidates, signatures, "{name} {error}");
    }
    Ok(())
}
