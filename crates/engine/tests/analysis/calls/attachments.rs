//! Keep the JVM declaration and its source navigation element distinct.
//! The same compiled API is tested with and without source attachments.
use super::{Arc, Config, Engine, IN, OUT, Result, calls, fs, json};
use std::{path::Path, process::Command};

enum Library {
    Scoped,
    Bounds,
    AbsentBound,
    AbsentParent,
    Collisions,
    Detached,
    Attached,
    DifferentRevision,
    CrossFile,
}

fn setup(home: &Path, library: Library) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/navigation/call-attachments");
    let (package, client, compiled, sources) = match library {
        Library::AbsentBound => ("types", "More.java", fixture.join("compiled"), None),
        Library::AbsentParent => ("types", "PartialUse.java", fixture.join("compiled"), None),
        Library::Bounds => ("types", "App.java", fixture.join("compiled"), None),
        Library::Scoped => ("vendor", "Lean.java", fixture.join("compiled"), None),
        Library::Collisions => (
            "sample",
            "Collisions.java",
            fixture.join("collide"),
            Some(fixture.join("collide")),
        ),
        Library::DifferentRevision | Library::CrossFile => (
            "check",
            "Client.java",
            fixture.join("compiled"),
            Some(fixture.join("sources")),
        ),
        Library::Attached => (
            "foreign",
            "Leaf.java",
            fixture.clone(),
            Some(fixture.clone()),
        ),
        Library::Detached => ("foreign", "Leaf.java", fixture.clone(), None),
    };
    let project = tempfile::tempdir()?;
    let root = project.path();
    let client_dir = if matches!(
        library,
        Library::Scoped | Library::Bounds | Library::AbsentBound | Library::AbsentParent
    ) {
        "src/consumer"
    } else {
        "src/local"
    };
    for path in [".idea", client_dir, "deps"] {
        fs::create_dir_all(root.join(path))?;
    }
    fs::copy(fixture.join("modules.xml"), root.join(".idea/modules.xml"))?;
    let mut module = fs::read_to_string(fixture.join("module.xml"))?;
    if sources.is_none() {
        let start = module.find("<SOURCES>").unwrap();
        let end = module.find("</SOURCES>").unwrap() + "</SOURCES>".len();
        module.replace_range(start..end, "");
    }
    fs::write(root.join("sample.iml"), module)?;
    fs::copy(
        fixture.join("local").join(client),
        root.join(client_dir).join(client),
    )?;
    if matches!(library, Library::Bounds) {
        for source in ["Variance.java", "More.java", "Bridge.java"] {
            fs::copy(
                fixture.join("local").join(source),
                root.join(client_dir).join(source),
            )?;
        }
    }
    let classes = tempfile::tempdir()?;
    let mut compiler = Command::new(home.join("bin/javac"));
    compiler.args(["-proc:none", "-d"]).arg(classes.path());
    for entry in fs::read_dir(compiled.join(package))? {
        compiler.arg(entry?.path());
    }
    let noise = tempfile::tempdir()?;
    if matches!(library, Library::Scoped) {
        for i in 0..110 {
            let file = noise.path().join(format!("Misc{i}.java"));
            fs::write(&file, format!("package vendor; public class Misc{i} {{}}"))?;
            compiler.arg(file);
        }
        // The same calls with unrelated field declarations. Reverse the
        // relative import order so neither end of the file is privileged.
        let source = fs::read_to_string(root.join(client_dir).join(client))?;
        for (name, count, first) in [
            ("Many", 110, false),
            ("First", 110, true),
            ("Edge", 94, false),
        ] {
            let imports = (0..count)
                .map(|i| format!("import vendor.Misc{i};\n"))
                .collect::<String>();
            let fields = (0..count)
                .map(|i| format!("    Misc{i} other{i};\n"))
                .collect::<String>();
            let real = "import vendor.Factory;\n";
            let all = if first {
                format!("{real}{imports}")
            } else {
                format!("{imports}{real}")
            };
            fs::write(
                root.join(format!("src/consumer/{name}.java")),
                source
                    .replace(real, &all)
                    .replace("class Lean {\n", &format!("class {name} {{\n{fields}")),
            )?;
        }
    }
    let run = compiler.output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    // Compile valid signatures first. Omit one declaration when packing
    // the jar, independently of the consumer's source and class path.
    let omit = match library {
        Library::AbsentBound => Some("types/Special.class"),
        Library::AbsentParent => Some("types/Other.class"),
        _ => None,
    };
    if let Some(file) = omit {
        fs::rename(
            classes.path().join(file),
            classes.path().join("omitted.class"),
        )?;
    }
    let pack = |name: &str, dir: &Path| -> Result<()> {
        let run = Command::new(home.join("bin/jar"))
            .arg("cf")
            .arg(root.join(name))
            .arg("-C")
            .arg(dir)
            .arg(package)
            .output()?;
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        Ok(())
    };
    pack("deps/api.jar", classes.path())?;
    if let Some(sources) = sources {
        pack("deps/api-sources.jar", &sources)?;
        if matches!(library, Library::CrossFile) {
            let run = Command::new(home.join("bin/jar"))
                .arg("uf")
                .arg(root.join("deps/api-sources.jar"))
                .arg("-C")
                .arg(fixture.join("cross"))
                .arg("check/Absent.java")
                .output()?;
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
        }
    }
    let engine = Engine::new(&[root.into()], Config::default())?;
    Ok((project, engine))
}

#[tokio::test]
async fn signatures_from_the_compiler_navigate_to_attached_methods_only_when_present() -> Result<()>
{
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    for attached in [false, true] {
        let (_project, engine) = setup(
            &home,
            if attached {
                Library::Attached
            } else {
                Library::Detached
            },
        )?;
        let path = if attached {
            "deps/api-sources.jar!/foreign/Frame.java"
        } else {
            "deps/api.jar!/foreign/Frame.class"
        };
        let out = calls(&engine, "local.Leaf.close", OUT, json!({"depth":1})).await?;
        assert!(
            out.contains("foreign.Frame.reset()") && out.contains(path),
            "{out}"
        );
        let overrides = calls(&engine, "foreign.Frame.close", OUT, json!({"depth":1})).await?;
        assert!(
            overrides.contains(path) && overrides.contains("local.Leaf.close()"),
            "{overrides}"
        );
        assert_eq!(overrides.lines().count(), 2, "{overrides}");
        let overrides = calls(&engine, "foreign.Metric.measure", OUT, json!({"depth":1})).await?;
        for owner in [
            "foreign.Frame",
            "foreign.BuiltIn",
            "local.Leaf",
            "local.Sibling",
        ] {
            assert!(
                overrides.contains(&format!("{owner}.measure()")),
                "{overrides}"
            );
        }
        assert_eq!(overrides.lines().count(), 5, "{overrides}");
        // A class already required for Leaf's hierarchy is also in the
        // archive member index. This is one declaration, not two sites.
        assert!(!overrides.contains(" usages,"), "{overrides}");
        assert_eq!(overrides.contains(".class"), !attached, "{overrides}");
    }
    Ok(())
}

#[tokio::test]
async fn incoming_dispatch_visits_library_callers_without_counting_siblings_or_unrelated_names()
-> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    for attached in [false, true] {
        let (_project, e) = setup(
            &home,
            if attached {
                Library::Attached
            } else {
                Library::Detached
            },
        )?;
        let tree = calls(&e, "local.Leaf.measure", IN, json!({"depth":1})).await?;
        assert_eq!(tree.lines().count(), if attached { 9 } else { 5 }, "{tree}");
        for name in [
            "Leaf.self",
            "Use.viaInterface",
            "Use.viaLeaf",
            "Use.viaParent",
        ] {
            assert!(tree.contains(name), "{tree}");
        }
        for name in [
            "Library.evaluate",
            "Library.frame",
            "Frame.sample",
            "Metric.twice",
        ] {
            assert_eq!(tree.contains(name), attached, "{tree}");
        }
        assert_eq!(
            tree.matches("[2 usages,").count(),
            if attached { 3 } else { 2 },
            "{tree}"
        );
        let put = calls(&e, "local.Leaf.put", IN, json!({"depth":1})).await?;
        assert_eq!(put.lines().count(), if attached { 6 } else { 4 }, "{put}");
        assert_eq!(
            put.contains("Frame.insert()") && put.contains("Library.push("),
            attached,
            "{put}"
        );
        let multi = calls(&e, "local.Leaf.finish", IN, json!({"depth":2})).await?;
        assert_eq!(
            multi.lines().count(),
            if attached { 7 } else { 1 },
            "{multi}"
        );
        if attached {
            assert!(
                multi.contains(
                    r#"treePath=["foreign.Frame.close()","foreign.Library.call(Frame)"]"#
                ),
                "{multi}"
            );
            assert!(multi.contains("local.Leaf.delegate()"), "{multi}");
            let base = calls(&e, "foreign.Metric.measure", IN, json!({"depth":1})).await?;
            assert_eq!(base.lines().count(), 14, "{base}");
            assert!(
                base.contains("Library.builtin(") && base.contains("Sibling.sampleOther()"),
                "{base}"
            );
            let child = calls(&e, "local.Leaf.close", IN, json!({"depth":1})).await?;
            assert!(
                !child.contains("Leaf.delegate()") && child.contains("Frame.check()"),
                "{child}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn mirror_lookup_uses_the_compiled_signature_even_when_the_attachment_changed() -> Result<()>
{
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_root, e) = setup(&home, Library::DifferentRevision)?;
    for (name, signature, matched) in [
        ("first", "Library.hit(int)", false),
        ("second", "Library.hit(String)", true),
        ("same", "Library.same(String)", false),
        ("missing", "Library.missing()", false),
        ("raw", "Library.raw(List<String>)", true),
        ("inner", "Library.Nested.number()", true),
    ] {
        let out = calls(&e, &format!("local.Client.{name}"), OUT, json!({"depth":1})).await?;
        assert!(out.contains(signature), "{out}");
        assert_eq!(
            out.contains("api-sources.jar!/check/Library.java"),
            matched,
            "{out}"
        );
        assert_eq!(
            out.contains("api.jar!/check/Library.class"),
            !matched,
            "{out}"
        );
    }
    let root = calls(&e, "check.Library.raw", IN, json!({"depth":1})).await?;
    assert!(
        root.starts_with("└─ + raw(List<String>)") && root.contains("local.Client.raw("),
        "{root}"
    );
    assert!(
        root.contains("api-sources.jar!/check/Library.java"),
        "{root}"
    );
    for name in ["documented", "supplement"] {
        assert!(
            calls(&e, &format!("check.Library.{name}"), IN, json!({"depth":1}))
                .await
                .is_err()
        );
    }
    Ok(())
}

#[tokio::test]
async fn unattached_declarations_can_call_a_compiled_api_without_becoming_roots() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_root, e) = setup(&home, Library::DifferentRevision)?;
    let hits = calls(&e, "check.Library.hit(String)", IN, json!({"depth":1})).await?;
    assert_eq!(hits.lines().count(), 5, "{hits}");
    for name in [
        "check.Absent.onlyInSource()",
        "check.Library.compiled()",
        "check.Library.documented()",
        "local.Client.second()",
    ] {
        assert!(hits.contains(name), "{hits}");
    }
    let hits = calls(&e, "check.Library.hit(int)", IN, json!({"depth":1})).await?;
    assert_eq!(hits.lines().count(), 2, "{hits}");
    assert!(hits.contains("local.Client.first()"), "{hits}");
    Ok(())
}

#[tokio::test]
async fn an_attachment_resolves_its_own_declarations_and_other_files_see_the_compiled_api()
-> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_root, e) = setup(&home, Library::CrossFile)?;
    for (name, local) in [("hit(int)", "first"), ("missing", "missing")] {
        let tree = calls(&e, &format!("check.Library.{name}"), IN, json!({"depth":2})).await?;
        assert_eq!(tree.lines().count(), 5, "{tree}");
        assert!(tree.contains(&format!("local.Client.{local}()")), "{tree}");
        assert!(
            tree.contains(r#"treePath=["check.Absent.onlyInSource()","check.Absent.other()"]"#),
            "{tree}"
        );
        assert!(!tree.contains("Library.another()"), "{tree}");
    }
    let tree = calls(&e, "check.Library.hit(String)", IN, json!({"depth":2})).await?;
    assert!(
        tree.contains(r#"treePath=["check.Library.compiled()","local.Client.visit()"]"#),
        "{tree}"
    );
    assert_eq!(tree.lines().count(), 8, "{tree}");
    Ok(())
}

#[tokio::test]
async fn incoming_usage_counts_merge_by_full_display_signature_across_library_sources() -> Result<()>
{
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_dir, e) = setup(&home, Library::Collisions)?;
    for target in ["local.Fixed.amount", "sample.Source.amount"] {
        let tree = calls(&e, target, IN, json!({"depth":1,"timeout":60000})).await?;
        assert_eq!(tree.lines().count(), 7, "{tree}");
        for signature in [
            "local.Client.normal(Source)",
            "sample.Source.Uses.normal(Source)",
            "local.Client.same(Date, Source)",
            "sample.Source.Uses.same(Date, Source)",
        ] {
            assert_eq!(tree.matches(signature).count(), 1, "{tree}");
        }
        assert_eq!(
            tree.matches("same(Date, Source) [2 usages").count(),
            2,
            "{tree}"
        );
        for (path, count) in [("anonymous Inspector.read()", 4), ("Worker.read()", 3)] {
            let head = format!("read() [{count} usages, filePath=\"src/local/Collisions.java\"");
            let item = tree.lines().find(|line| line.contains(path)).unwrap_or("");
            assert!(item.contains(&head), "{tree}");
            let child = calls(
                &e,
                target,
                IN,
                json!({"depth":1,"treePath":[path],"timeout":60000}),
            )
            .await?;
            assert!(
                child
                    .lines()
                    .next()
                    .is_some_and(|line| line.contains(&head)),
                "{child}"
            );
            assert_eq!(child.lines().count(), 2, "{child}");
            if count == 4 {
                assert!(child.contains("work(Source) [2 usages"), "{child}");
            } else {
                assert!(
                    child.contains("local.Client.inner(Source)")
                        || child.contains("local.Client.other(Source)"),
                    "{child}"
                );
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn outgoing_calls_visit_named_local_class_bodies_and_keep_the_local_constructor_path()
-> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_dir, e) = setup(&home, Library::Collisions)?;
    for method in ["inner", "other"] {
        let tree = calls(
            &e,
            &format!("local.Client.{method}"),
            OUT,
            json!({"depth":1,"timeout":60000}),
        )
        .await?;
        assert_eq!(tree.lines().count(), 4, "{tree}");
        for sig in ["Worker.Worker()", "Worker.read()", "sample.Source.amount()"] {
            assert!(tree.contains(sig), "{tree}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn unrelated_imports_cannot_displace_the_receivers_of_the_requested_method() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_project, engine) = setup(&home, Library::Scoped)?;
    let mut failures = Vec::new();
    for (method, targets) in [
        (
            "matches",
            &["java.lang.String.equalsIgnoreCase(String)"][..],
        ),
        (
            "implicit",
            &["java.lang.String.length()", "java.lang.String.trim()"],
        ),
        (
            "check",
            &[
                "vendor.Step.check(String)",
                "vendor.Step.end()",
                "vendor.Finish.ok()",
                "vendor.Parent.param(String, String...)",
                "vendor.Factory.start()",
            ],
        ),
        (
            "size",
            &[
                "vendor.Box.get()",
                "java.lang.String.length()",
                "vendor.Factory.of(String)",
            ],
        ),
    ] {
        for class in ["Lean", "First", "Many", "Edge"] {
            let query = format!("consumer.{class}.{method}");
            let tree = calls(&engine, &query, OUT, json!({"depth":1})).await?;
            let actual: Vec<_> = tree
                .lines()
                .skip(1)
                .filter_map(|line| {
                    line.split_once("treePath=[\"")?
                        .1
                        .split_once("\"]")
                        .map(|(s, _)| s)
                })
                .collect();
            if actual != targets
                || (matches!(method, "matches" | "check") && !tree.contains("[2 usages,"))
            {
                failures.push(format!("{query} {tree}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[tokio::test]
async fn applicable_generic_overloads_use_complete_sdk_and_dependency_bounds() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_project, engine) = setup(&home, Library::Bounds)?;
    let mut failures = Vec::new();
    for (name, owner, method, origin) in [
        ("defaulted", "Box", "expect", Some("load")),
        ("direct", "Box", "expect", None),
        ("specific", "SpecialBox", "expect", Some("special")),
        ("specificDirect", "SpecialBox", "expect", None),
        ("userDefault", "Box", "user", None),
        ("userBound", "SpecialBox", "user", None),
        ("sdkDefault", "Box", "sdk", None),
        ("sdkBound", "OrderedBox", "sdk", None),
        ("failDefault", "Box", "fails", None),
        ("failBound", "FailureBox", "fails", None),
    ] {
        let query = format!("consumer.App.{name}");
        let tree = calls(&engine, &query, OUT, json!({"depth":1})).await?;
        if !tree.contains(&format!(r#"treePath=["types.{owner}.equalTo(Object)"]"#))
            || !tree.contains(&format!(r#"treePath=["types.Checks.{method}(T)"]"#))
            || origin
                .is_some_and(|m| !tree.contains(&format!(r#"treePath=["types.Origin.{m}()"]"#)))
            || tree.lines().count() != 3 + usize::from(origin.is_some())
        {
            failures.push(format!("{query} {tree}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[tokio::test]
async fn partial_classpaths_and_boxing_still_select_applicable_returns() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    for library in [Library::Bounds, Library::AbsentBound] {
        let (_project, engine) = setup(&home, library)?;
        for (arg, expected) in [
            ("string", "OrderedBox"),
            ("exception", "FailureBox"),
            ("plain", "Box"),
            ("number", "OrderedBox"),
            ("bool", "OrderedBox"),
            ("object", "Box"),
        ] {
            for (name, owner) in [("expect", expected), ("user", "Box")] {
                let query = format!("consumer.More.{arg}{name}");
                let tree = calls(&engine, &query, OUT, json!({"depth":1})).await?;
                assert_eq!(tree.lines().count(), 3, "{query} {tree}");
                assert!(
                    tree.contains(&format!("types.{owner}.equalTo(Object)")),
                    "{query} {tree}"
                );
            }
        }
    }
    let (_project, engine) = setup(&home, Library::AbsentParent)?;
    for name in ["expect", "user", "sdk", "fails"] {
        let query = format!("consumer.PartialUse.test{name}");
        let tree = calls(&engine, &query, OUT, json!({"depth":1})).await?;
        assert_eq!(tree.lines().count(), 3, "{query} {tree}");
        assert!(tree.contains("types.Box.equalTo(Object)"), "{query} {tree}");
    }
    Ok(())
}

#[tokio::test]
async fn inferred_bounds_compare_the_actual_inherited_type_arguments() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_project, engine) = setup(&home, Library::Bounds)?;
    let mut failures = Vec::new();
    let ordered = [
        true, true, false, false, true, true, false, true, true, false, false, false, true, true,
        false, false, true,
    ];
    for (i, matches) in ordered.into_iter().enumerate() {
        let query = format!("consumer.Variance.probe{i}");
        let tree = calls(&engine, &query, OUT, json!({"depth":1})).await?;
        let owner = if matches { "OrderedBox" } else { "Box" };
        if tree.lines().count() != 3
            || !tree.contains(&format!("types.{owner}.equalTo(Object)"))
            || !tree.contains("types.Checks.sdk(T)")
        {
            failures.push(format!("{query} expected {owner} {tree}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[tokio::test]
async fn method_type_variables_retain_their_own_upper_bounds_when_forwarded() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_project, engine) = setup(&home, Library::Bounds)?;
    for (name, target) in [
        ("same", "read(Class<A>)"),
        ("other", "read(Class<A>)"),
        ("fromClass", "read(Class<A>)"),
        ("chain", "read(Class<A>)"),
        ("both", "read(Class<A>)"),
        ("second", "read(Class<A>)"),
        ("direct", "value(T)"),
        ("recursive", "compare(K)"),
        ("self", "compare(K)"),
        ("wide", "compare(K)"),
        ("plain", "value(T)"),
        ("concrete", "read(Class<A>)"),
    ] {
        let query = format!("consumer.Bridge.{name}");
        let tree = calls(&engine, &query, OUT, json!({"depth":1})).await?;
        assert_eq!(tree.lines().count(), 2, "{query} {tree}");
        assert!(
            tree.contains(&format!(r#"treePath=["consumer.Provider.{target}"]"#)),
            "{query} {tree}"
        );
    }
    Ok(())
}
