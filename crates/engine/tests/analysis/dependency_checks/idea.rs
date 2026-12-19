use super::{USER, errors, expected, library, messages, open};
use anyhow::{Context, Result};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn idea_test_dependency_is_confined_to_its_own_source_set_and_validation() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    library(&jdk, &root.join("lib/store.jar"), "Exception")?;
    fs::create_dir_all(root.join(".idea"))?;
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><modules>
    <module filepath="$PROJECT_DIR$/app/app.iml"/>
    <module filepath="$PROJECT_DIR$/other/other.iml"/>
    </modules></project>"#,
    )?;
    let dep = r#"<orderEntry type="module-library" scope="TEST">
        <library name="storage"><CLASSES><root url="jar://$PROJECT_DIR$/lib/store.jar!/"/></CLASSES></library>
    </orderEntry>"#;
    for (name, deps) in [("app", dep), ("other", "")] {
        fs::create_dir_all(root.join(name))?;
        fs::write(
            root.join(format!("{name}/{name}.iml")),
            format!(
                r#"<module>
        <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_1_8">
        <content url="file://$MODULE_DIR$">
        <sourceFolder url="file://$MODULE_DIR$/code" isTestSource="false"/>
        <sourceFolder url="file://$MODULE_DIR$/spec" isTestSource="true"/>
        </content>{deps}</component></module>"#
            ),
        )?;
    }
    let paths = [
        "app/spec/Sample.java",
        "app/code/Main.java",
        "other/spec/Other.java",
        "app/spec/Again.java",
    ];
    for (n, path) in paths.iter().enumerate() {
        let p = root.join(path);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, USER.replace("Example", &format!("Example{n}")))?;
    }
    let e = super::super::spring::open(root)?;
    let results = e
        .call(
            "lint_files",
            json!({"files":paths,"min_severity":"error"}),
            Default::default(),
        )
        .await?;
    let items = results["items"].as_array().unwrap();
    assert_eq!(items.len(), 4, "{results}");
    for (n, item) in items.iter().enumerate() {
        assert_eq!(item["filePath"], paths[n]);
        assert!(item.get("notAnalyzedReason").is_none(), "{item}");
        let report = messages(item["problems"].as_array().context("missing results")?)?;
        assert_eq!(
            report,
            if matches!(n, 0 | 3) {
                expected(true)
            } else {
                vec![]
            },
            "{item}"
        );
    }
    let strict = open(root)?;
    for engine in [&strict, &e] {
        for n in 0..paths.len() {
            let symbol = format!("demo.Example{n}.read");
            let outgoing = engine
                .call(
                    "analyze_calls",
                    json!({
                        "symbolFqn":symbol, "analysisKind":"OUTGOING_CALLS", "depth":1
                    }),
                    Default::default(),
                )
                .await?;
            assert_eq!(
                outgoing
                    .as_str()
                    .unwrap()
                    .contains("ext.Storage.fetch(int)"),
                matches!(n, 0 | 3),
                "{symbol}: {outgoing}"
            );
        }
        let incoming = engine
            .call(
                "analyze_calls",
                json!({
                    "symbolFqn":"ext.Storage.fetch(int)", "analysisKind":"INCOMING_CALLS","depth":1
                }),
                Default::default(),
            )
            .await?;
        for n in 0..paths.len() {
            let symbol = format!("demo.Example{n}.read(");
            assert_eq!(
                incoming.as_str().unwrap().contains(&symbol),
                matches!(n, 0 | 3),
                "{symbol}: {incoming}"
            );
        }
        // Each visible file declares two callers, handled(...) and read(...).
        assert_eq!(incoming.as_str().unwrap().lines().count(), 5, "{incoming}");
        let page = engine
            .call(
                "analyze_calls",
                json!({
                    "symbolFqn":"ext.Storage.fetch(int)", "analysisKind":"INCOMING_CALLS",
                    "depth":1, "maxChildren":1, "childOffset":3
                }),
                Default::default(),
            )
            .await?;
        let page = page.as_str().unwrap();
        assert!(
            page.contains("demo.Example3.read(Storage)") && !page.contains(" more "),
            "{page}"
        );
        let hidden = engine
            .call(
                "analyze_calls",
                json!({
                    "symbolFqn":"ext.Storage.fetch(int)", "analysisKind":"INCOMING_CALLS",
                    "treePath":["demo.Example1.read(Storage)"]
                }),
                Default::default(),
            )
            .await
            .unwrap_err();
        assert!(
            hidden.to_string().contains("treePath component not found"),
            "{hidden}"
        );
    }
    for (n, path) in paths.iter().enumerate() {
        let request = json!({"filePath":path,"line":6,"column":37});
        let report = strict
            .call("get_symbol_info", request.clone(), Default::default())
            .await?;
        let enhanced = e.call("get_symbol_info", request, Default::default()).await;
        if matches!(n, 0 | 3) {
            assert_eq!(
                report["symbolInfo"]["declarationFile"], "lib/store.jar!/ext/Storage.class",
                "{report}"
            );
            assert_eq!(report["symbolInfo"]["name"], "fetch");
            assert_eq!(enhanced?, report);
        } else {
            assert_eq!(
                report,
                json!({"documentation":""}),
                "{path} should not see test classes"
            );
            assert!(enhanced.is_err(), "{path} returned {enhanced:?}");
        }
    }
    let validate = e
        .call(
            "validate_changes",
            json!({"filePaths":[paths[0]]}),
            Default::default(),
        )
        .await?;
    assert_eq!(validate["status"], "failed", "{validate}");
    assert_eq!(validate["analysis"]["errors"], 4, "{validate}");
    Ok(())
}

#[tokio::test]
async fn reordering_identical_class_names_rebinds_the_first_matching_jar() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for (name, parent) in [("a", "Exception"), ("z", "RuntimeException")] {
        library(&jdk, &root.join(format!("deps/{name}.jar")), parent)?;
    }
    fs::create_dir_all(root.join(".idea"))?;
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><modules>
    <module filepath="$PROJECT_DIR$/app.iml"/>
    </modules></project>"#,
    )?;
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/Example.java"), USER)?;
    let order = |first: &str, second: &str| {
        fs::write(
            root.join("app.iml"),
            format!(
                r#"<module>
        <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_1_8">
        <content url="file://$MODULE_DIR$"><sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/></content>
        <orderEntry type="module-library">
            <library name="storage"><CLASSES>
                <root url="jar://$PROJECT_DIR$/deps/{first}.jar!/"/>
                <root url="jar://$PROJECT_DIR$/deps/{second}.jar!/"/>
            </CLASSES></library>
        </orderEntry></component></module>"#
            ),
        )
    };
    order("z", "a")?;
    let e = open(root)?;
    for (first, second, checked) in [("z", "a", false), ("a", "z", true), ("z", "a", false)] {
        order(first, second)?;
        let report = e
            .call(
                "get_symbol_info",
                json!({"filePath":"src/Example.java","line":6,"column":37}),
                Default::default(),
            )
            .await?;
        assert_eq!(
            report["symbolInfo"]["declarationFile"],
            format!("deps/{first}.jar!/ext/Storage.class"),
            "{report}"
        );
        assert_eq!(
            errors(&e, "src/Example.java").await?,
            expected(checked),
            "{first}.jar precedes {second}.jar"
        );
    }
    Ok(())
}

#[tokio::test]
async fn supertype_completeness_and_visible_signatures_have_different_scopes() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    library(&jdk, &root.join("deps/storage.jar"), "Exception")?;
    fs::create_dir_all(root.join(".idea"))?;
    let dep = |scope: &str, export: bool| {
        format!(
            r#"<orderEntry type="module-library" scope="{scope}" {}>
        <library name="storage"><CLASSES><root url="jar://$MODULE_DIR$/../deps/storage.jar!/"/></CLASSES></library>
    </orderEntry>"#,
            if export { "exported=\"\"" } else { "" }
        )
    };
    let module = |name: &str| format!(r#"<orderEntry type="module" module-name="{name}"/>"#);
    let mut modules = String::new();
    for (name, deps) in [
        ("tests", dep("TEST", false)),
        ("transit", dep("COMPILE", false)),
        ("consumer", module("transit")),
        ("exported", dep("COMPILE", true)),
        ("linked", module("exported")),
        ("other", String::new()),
        ("base", String::new()),
        ("via", module("base")),
        ("endpoint", module("via")),
    ] {
        modules.push_str(&format!(
            r#"<module filepath="$PROJECT_DIR$/{name}/{name}.iml"/>"#
        ));
        fs::create_dir_all(root.join(name))?;
        fs::write(
            root.join(format!("{name}/{name}.iml")),
            format!(
                r#"<module type="JAVA_MODULE" version="4">
        <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17">
        <content url="file://$MODULE_DIR$">
        <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/>
        <sourceFolder url="file://$MODULE_DIR$/spec" isTestSource="true"/>
        </content>{deps}</component></module>"#
            ),
        )?;
    }
    fs::write(
        root.join(".idea/modules.xml"),
        format!("<project><modules>{modules}</modules></project>"),
    )?;
    fs::create_dir_all(root.join("base/src/front"))?;
    fs::write(
        root.join("base/src/front/Storage.java"),
        "package front; public class Storage { protected void configure(String name) {} }",
    )?;
    fs::create_dir_all(root.join("via/src/mid"))?;
    fs::write(
        root.join("via/src/mid/Bridge.java"),
        "package mid; public class Bridge extends front.Storage {}",
    )?;
    let mut files = Vec::new();
    let mut expected = Vec::new();
    for (module, source, pkg, base, lines) in [
        ("tests", "spec", "testonly", "Middle", vec![3, 5]),
        ("tests", "src", "production", "Middle", vec![]),
        ("tests", "spec", "indirect", "production.Middle", vec![]),
        ("transit", "src", "normal", "Middle", vec![3, 5]),
        ("consumer", "src", "client", "normal.Middle", vec![3, 4, 5]),
        ("exported", "src", "shared", "Middle", vec![3, 5]),
        ("linked", "src", "linked", "shared.Middle", vec![3, 5]),
        ("other", "src", "unrelated", "shared.Middle", vec![]),
        ("via", "src", "near", "mid.Bridge", vec![3, 5]),
        ("endpoint", "src", "far", "mid.Bridge", vec![3, 4, 5]),
        ("endpoint", "src", "direct", "front.Storage", vec![]),
        ("other", "src", "sibling", "front.Storage", vec![]),
    ] {
        let path = format!("{module}/{source}/{pkg}");
        fs::create_dir_all(root.join(&path))?;
        if base == "Middle" {
            fs::write(
                root.join(&path).join("Middle.java"),
                format!("package {pkg}; import ext.*; public class Middle extends Storage {{}}"),
            )?;
        }
        let leaf = format!("{path}/Leaf.java");
        fs::write(
            root.join(&leaf),
            format!(
                "package {pkg};\nfinal class Leaf extends {base} {{\n    protected String data;\n    protected void configure(String name) {{data=name;}}\n    protected void configure(int count) {{}}\n}}\n"
            ),
        )?;
        files.push(leaf);
        expected.push(lines);
    }
    let engine = open(root)?;
    let results = engine
        .call(
            "lint_files",
            json!({"files":files,"min_severity":"warning"}),
            Default::default(),
        )
        .await?;
    let items = results["items"].as_array().unwrap();
    assert_eq!(items.len(), files.len());
    let actual = items
        .iter()
        .map(|item| {
            item["problems"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| row["inspectionId"] == "ProtectedMemberInFinalClass")
                .map(|row| row["line"].as_u64().unwrap())
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(actual, expected, "{files:?}");
    Ok(())
}
