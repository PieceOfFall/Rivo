use super::{Client, Result, json};
use std::fs;

const SOURCE: &str = include_str!("../fixtures/navigation/returns/Flow.java");

#[test]
fn self_references_see_the_value_before_the_assignment_and_keep_the_server_alive() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = "src/flow/Flow.java";
    fs::create_dir_all(dir.path().join("src/flow"))?;
    fs::write(dir.path().join(path), SOURCE)?;
    let mut mcp = Client::new(dir.path(), &[])?;
    // Return annotations and inferred parameter annotations have different lifetimes.
    let cases = [
        ("choose", None, 0),
        ("nested", None, 0),
        ("unchanged", Some("NotNull"), 0),
        ("finalWrite", Some("NotNull"), 0),
        ("dropped", Some("Nullable"), 0),
        ("guarded", Some("NotNull"), 0),
        ("branch", Some("NotNull"), 0),
        ("partial", None, 0),
        ("otherScope", Some("NotNull"), 0),
        ("loop", None, 0),
        ("dereferenced", Some("NotNull"), 1),
        ("maybeDereferenced", None, 0),
        ("overwritten", None, 1),
        ("indirect", Some("NotNull"), 0),
        ("assignedTwice", Some("NotNull"), 0),
        ("compound", Some("NotNull"), 0),
        ("readField", Some("NotNull"), 0),
        ("after", Some("NotNull"), 0),
    ];
    for (i, (name, result, params)) in cases.into_iter().enumerate() {
        let (row, column) = SOURCE
            .lines()
            .enumerate()
            .find_map(|(row, line)| line.find(&format!("{name}(")).map(|col| (row + 1, col + 1)))
            .unwrap();
        let reply = mcp.call(
            i as i32 + 2,
            "get_symbol_info",
            json!({"filePath":path, "line":row, "column":column}),
        )?;
        assert_ne!(reply["isError"], true, "{reply}");
        let doc = reply["structuredContent"]["documentation"]
            .as_str()
            .unwrap();
        let (head, tail) = doc.split_once(&format!("{name}(")).expect(doc);
        assert_eq!(
            head.contains("_@NotNull_"),
            result == Some("NotNull"),
            "{doc}"
        );
        assert_eq!(
            head.contains("_@Nullable_"),
            result == Some("Nullable"),
            "{doc}"
        );
        assert_eq!(tail.matches("_@NotNull_").count(), params, "{doc}");
    }
    Ok(())
}

#[test]
fn both_arms_can_share_a_long_chain_of_earlier_values() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = "src/Chain.java";
    fs::create_dir_all(dir.path().join("src"))?;
    let header = "final class Chain { static String choose(boolean b) {";
    let source = format!(
        "{header}\nString s = \"start\";\n{}return s;\n}} }}",
        "s = b ? s : s;\n".repeat(2048)
    );
    fs::write(dir.path().join(path), source)?;
    let mut mcp = Client::new(dir.path(), &[])?;
    let reply = mcp.call(
        2,
        "get_symbol_info",
        json!({"filePath":path, "line":1, "column":header.find("choose").unwrap()+1}),
    )?;
    assert_ne!(reply["isError"], true, "{reply}");
    let doc = reply["structuredContent"]["documentation"]
        .as_str()
        .unwrap();
    let (head, _) = doc.split_once("choose(").expect(doc);
    assert!(head.contains("_@NotNull_"), "{doc}");
    Ok(())
}

fn sdk_project() -> Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join(".idea"))?;
    fs::write(
        dir.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="temurin21" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    Ok(dir)
}

fn contracts(file: &str, source: &str, expected: &[(&str, Option<&str>)]) -> Result<()> {
    let dir = sdk_project()?;
    let folder = source
        .lines()
        .next()
        .unwrap()
        .trim_start_matches("package ")
        .trim_end_matches(';');
    let path = format!("src/{folder}/{file}.java");
    fs::create_dir_all(dir.path().join("src").join(folder))?;
    fs::write(dir.path().join(&path), source)?;
    let mut mcp = Client::new(dir.path(), &[])?;
    let mut different = Vec::new();
    for (i, &(name, expected)) in expected.iter().enumerate() {
        let (row, col) = source
            .lines()
            .enumerate()
            .find_map(|(n, line)| {
                line.find(&format!(" {name}("))
                    .map(|offset| (n + 1, offset + 2))
            })
            .unwrap_or_else(|| panic!("{name} not found"));
        let reply = mcp.call(
            i as i32 + 2,
            "get_symbol_info",
            json!({"filePath":path,"line":row,"column":col}),
        )?;
        assert_ne!(reply["isError"], true, "{reply}");
        let doc = reply["structuredContent"]["documentation"]
            .as_str()
            .unwrap()
            .replace('\u{a0}', " ");
        assert!(doc.contains(&format!("{name}(")), "{doc}");
        let actual = doc
            .split_once("_@Contract(")
            .map(|(_, s)| s.split_once(")_[").expect(&doc).0);
        if actual != expected {
            different.push(format!("{name}: {actual:?}, expected {expected:?}"));
        }
    }
    assert!(different.is_empty(), "{}", different.join("\n"));
    Ok(())
}

const PURE: Option<&str> = Some("pure = true");
const WRITES_THIS: Option<&str> = Some("mutates = \"this\"");

#[test]
fn mutation_signatures_distinguish_locals_from_fields_across_branches() -> Result<()> {
    contracts(
        "Flow",
        SOURCE,
        &[
            ("choose", PURE),
            ("nested", WRITES_THIS),
            ("unchanged", PURE),
            ("finalWrite", PURE),
            ("dropped", PURE),
            (
                "guarded",
                Some("value = \"null -> fail; !null -> param1\", pure = true"),
            ),
            ("branch", PURE),
            ("partial", PURE),
            ("otherScope", WRITES_THIS),
            ("loop", PURE),
            ("dereferenced", Some("value = \"_ -> param1\", pure = true")),
            (
                "maybeDereferenced",
                Some("value = \"_, _ -> param1\", pure = true"),
            ),
            ("overwritten", PURE),
            ("indirect", PURE),
            ("assignedTwice", PURE),
            ("compound", PURE),
            ("readField", WRITES_THIS),
            ("after", PURE),
        ],
    )
}

#[test]
fn contracts_combine_mutation_evidence_and_one_resolved_call() -> Result<()> {
    let conditional = Some("value = \"null -> fail; !null -> param1\", pure = true");
    let fresh = Some("value = \" -> new\", pure = true");
    let fails = Some("value = \"_ -> fail\", pure = true");
    contracts(
        "Purity",
        include_str!("../fixtures/navigation/returns/Purity.java"),
        &[
            ("testRead", PURE),
            ("testReadVolatile", None),
            ("testWrite", WRITES_THIS),
            ("testVoid", PURE),
            ("testChange", WRITES_THIS),
            ("testStatic", None),
            ("testElement", None),
            ("testParameter", None),
            ("testRebound", PURE),
            ("testLocalArray", PURE),
            ("testFail", fails),
            ("testFailMessage", fails),
            (
                "testConditional",
                Some("value = \"false -> fail\", pure = true"),
            ),
            ("testAbs", PURE),
            ("testText", PURE),
            ("testObject", fresh),
            ("testList", fresh),
            ("testWithNull", conditional),
            ("testWithNullCheck", conditional),
            (
                "testIgnoredCall",
                Some("value = \"_ -> param1\", pure = true"),
            ),
            ("testDelegate", PURE),
            ("testRecursive", PURE),
            ("testTwo", None),
        ],
    )
}

#[test]
fn signature_respects_light_tree_field_classification_before_call_resolution() -> Result<()> {
    contracts(
        "Mutation",
        include_str!("../fixtures/navigation/returns/Mutation.java"),
        &[
            ("own", WRITES_THIS),
            ("other", None),
            ("local", WRITES_THIS),
            ("readFlag", Some("value = \"_ -> param1\", pure = true")),
            ("readThis", PURE),
            ("readPeer", PURE),
            ("arrayAlias", None),
            ("arrayRewritten", None),
            ("arrayFresh", PURE),
            ("arrayList", None),
            ("arrayField", None),
            ("locked", PURE),
            ("fluent", Some("value = \" -> this\", mutates = \"this\"")),
            ("delegatesOwn", WRITES_THIS),
            ("delegatesOther", None),
            ("callsTwice", None),
            ("overloaded", PURE),
            ("overloadedString", WRITES_THIS),
            ("throwsOnly", Some("value = \" -> fail\", pure = true")),
            ("localClass", PURE),
            ("deferred", PURE),
            ("callStatic", None),
            ("shadowedLibrary", None),
            ("localMath", None),
        ],
    )
}

const DELEGATES: &str = include_str!("../fixtures/navigation/returns/Delegates.java");

#[test]
fn delegation_uses_the_resolved_declaration_and_the_selected_overload() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = "src/reference/Delegates.java";
    fs::create_dir_all(dir.path().join("src/reference"))?;
    fs::write(dir.path().join(path), DELEGATES)?;
    let mut mcp = Client::new(dir.path(), &[])?;
    for (i, name) in [
        "reflective",
        "direct",
        "viaArgs",
        "sameName",
        "maybeNull",
        "identity",
        "identityWithMessage",
        "lazyMessage",
        "custom",
        "viaLeft",
    ]
    .into_iter()
    .enumerate()
    {
        let (row, col) = DELEGATES
            .lines()
            .enumerate()
            .find_map(|(n, line)| {
                line.find(&format!(" {name}("))
                    .map(|offset| (n + 1, offset + 2))
            })
            .unwrap();
        let reply = mcp.call(
            i as i32 + 2,
            "get_symbol_info",
            json!({"filePath":path,"line":row,"column":col}),
        )?;
        assert_ne!(reply["isError"], true, "{reply}");
        let doc = reply["structuredContent"]["documentation"]
            .as_str()
            .unwrap();
        let (head, _) = doc.split_once(&format!("{name}(")).expect(doc);
        assert_eq!(head.contains("_@NotNull_"), i < 3, "{doc}");
        assert!(!head.contains("_@Nullable_"), "{doc}");
    }
    Ok(())
}

#[test]
fn require_non_null_distinguishes_the_supplier_and_custom_overloads() -> Result<()> {
    let checked = Some("value = \"null -> fail; !null -> param1\", pure = true");
    contracts(
        "Delegates",
        DELEGATES,
        &[
            ("reflective", None),
            ("direct", None),
            ("viaArgs", None),
            ("sameName", None),
            ("maybeNull", Some("\"_, true -> null; _, false -> !null\"")),
            ("identity", checked),
            ("identityWithMessage", checked),
            ("lazyMessage", Some("\"null -> fail; !null -> param1\"")),
            ("custom", PURE),
            ("viaLeft", Some("\"true, _, _ -> !null\"")),
        ],
    )
}

fn method_info(
    client: &mut Client,
    request: i32,
    path: &str,
    source: &str,
    name: &str,
) -> Result<String> {
    let (row, col) = source
        .lines()
        .enumerate()
        .find_map(|(row, line)| {
            line.find(&format!(" {name}("))
                .map(|column| (row + 1, column + 2))
        })
        .unwrap_or_else(|| panic!("No method {name}"));
    let reply = client.call(
        request,
        "get_symbol_info",
        json!({"filePath":path,"line":row,"column":col}),
    )?;
    assert_ne!(reply["isError"], true, "{reply}");
    let doc = reply["structuredContent"]["documentation"]
        .as_str()
        .unwrap()
        .replace('\u{a0}', " ");
    assert!(doc.contains(&format!("{name}(")), "{doc}");
    Ok(doc)
}

fn annotations(doc: &str) -> Vec<&str> {
    doc.split("_@")
        .skip(1)
        .map(|part| part.split_once("_[").expect(doc).0)
        .collect()
}

#[test]
fn delegation_names_are_merged_before_nullability_is_published() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = "src/reference/Branches.java";
    let source = include_str!("../fixtures/navigation/returns/Branches.java");
    fs::create_dir_all(dir.path().join("src/reference"))?;
    fs::write(dir.path().join(path), source)?;
    let mut client = Client::new(dir.path(), &[])?;
    let expected: &[(&str, &[&str])] = &[
        ("current", &["Contract(value = \" -> this\", pure = true)"]),
        ("type", &["Contract(pure = true)"]),
        ("buildStream", &["Contract(\"_ -> !null\")"]),
        ("different", &["Contract(\"_, _, _ -> !null\")"]),
        ("same", &["NotNull"]),
        ("mixed", &["Contract(pure = true)", "NotNull"]),
        (
            "nullable",
            &["Contract(value = \"true, _ -> !null; false, _ -> null\", pure = true)"],
        ),
        ("disjoint", &["Contract(\"_, _, _ -> !null\")"]),
        ("writes", &[]),
        (
            "uncertain",
            &["Contract(value = \"true, _ -> null; false, _ -> param2\", pure = true)"],
        ),
        ("cast", &["Contract(value = \"_ -> param1\", pure = true)"]),
    ];
    for (i, &(name, expected)) in expected.iter().enumerate() {
        let doc = method_info(&mut client, i as i32 + 2, path, source, name)?;
        assert_eq!(annotations(&doc), expected, "{doc}");
    }
    Ok(())
}

const DEFAULTS: &str = include_str!("../fixtures/navigation/returns/Defaults.java");
const MARKED_PACKAGE: &str =
    include_str!("../fixtures/navigation/returns/jspecify/package-info.java");

fn jspecify_project() -> Result<tempfile::TempDir> {
    let dir = sdk_project()?;
    let path = dir.path().join("src/org/jspecify/annotations");
    fs::create_dir_all(&path)?;
    fs::write(
        path.join("Nullable.java"),
        include_str!("../fixtures/inspections/type_use/org/jspecify/annotations/Nullable.java"),
    )?;
    fs::write(
        path.join("NullMarked.java"),
        include_str!("../fixtures/navigation/returns/jspecify/NullMarked.java"),
    )?;
    fs::write(
        path.join("NullUnmarked.java"),
        include_str!("../fixtures/navigation/returns/jspecify/NullUnmarked.java"),
    )?;
    fs::create_dir_all(dir.path().join("src/defaults"))?;
    fs::write(dir.path().join("src/defaults/Defaults.java"), DEFAULTS)?;
    Ok(dir)
}

#[test]
fn container_defaults_filter_inferred_annotations_and_contracts() -> Result<()> {
    let dir = jspecify_project()?;
    let path = "src/defaults/Defaults.java";
    fs::write(
        dir.path().join("src/defaults/package-info.java"),
        MARKED_PACKAGE,
    )?;
    let mut client = Client::new(dir.path(), &[])?;
    let pure = &["Contract(pure = true)"][..];
    let expected: &[(&str, &[&str])] = &[
        ("fixed", pure),
        ("len", pure),
        ("array", &["Contract(value = \"_ -> new\", pure = true)"]),
        ("generic", &["Contract(\"_ -> param1\")"]),
        ("genericInput", &[]),
        ("genericArray", pure),
        ("mayNull", pure),
        ("optOut", pure),
        ("maybe", pure),
        ("optIn", pure),
        ("explicit", pure),
        (
            "testGuard",
            &["Contract(value = \"!null -> param1\", pure = true)"],
        ),
        ("child", pure),
    ];
    for (i, &(name, expected)) in expected.iter().enumerate() {
        let doc = method_info(&mut client, 2 + i as i32, path, DEFAULTS, name)?;
        assert_eq!(annotations(&doc), expected, "{doc}");
    }
    Ok(())
}

#[test]
fn a_package_info_only_edit_recomputes_container_defaults() -> Result<()> {
    let dir = jspecify_project()?;
    let path = "src/defaults/Defaults.java";
    let package = dir.path().join("src/defaults/package-info.java");
    let comment = "/** @NullMarked */ package defaults;";
    fs::write(&package, comment)?;
    let mut client = Client::new(dir.path(), &[])?;
    for (i, (header, inferred)) in [(comment, true), (MARKED_PACKAGE, false), (comment, true)]
        .into_iter()
        .enumerate()
    {
        if i != 0 {
            fs::write(&package, header)?;
        }
        let doc = method_info(&mut client, i as i32 + 2, path, DEFAULTS, "fixed")?;
        assert_eq!(doc.contains("_@NotNull_"), inferred, "{doc}");
    }
    Ok(())
}

#[test]
fn override_inspections_resolve_the_annotation_in_the_package_descriptors_scope() -> Result<()> {
    let dir = jspecify_project()?;
    for (name, header) in [
        (
            "marked",
            "@NullMarked package marked; import org.jspecify.annotations.NullMarked;",
        ),
        (
            "fully",
            "@org.jspecify.annotations.NullMarked package fully;",
        ),
        ("comment", "/** @NullMarked */ package comment;"),
        ("other", "@NullMarked package other;"),
        ("parent.child", "package parent.child;"),
        (
            "both",
            "@NullMarked @NullUnmarked package both; import org.jspecify.annotations.*;",
        ),
        (
            "loose",
            "@NullUnmarked package loose; import org.jspecify.annotations.*;",
        ),
    ] {
        let base = dir.path().join("src").join(name.replace('.', "/"));
        fs::create_dir_all(&base)?;
        fs::write(base.join("package-info.java"), header)?;
        fs::write(
            base.join("Service.java"),
            format!(
                "package {name};\npublic interface Service {{\n    String map(String input);\n}}\n"
            ),
        )?;
        let package = format!("use{}", name.split('.').next().unwrap());
        let adapter = dir.path().join("src").join(&package);
        fs::create_dir_all(&adapter)?;
        fs::write(
            adapter.join("Adapter.java"),
            format!(
                "package {package};\n\npublic final class Adapter implements {name}.Service {{\n    @Override\n    public String map(String input) {{\n        return input.trim();\n    }}\n}}\n"
            ),
        )?;
    }
    fs::write(
        dir.path().join("src/other/NullMarked.java"),
        "package other; public @interface NullMarked {}",
    )?;
    fs::write(
        dir.path().join("src/parent/package-info.java"),
        "@org.jspecify.annotations.NullMarked package parent;",
    )?;
    let mut client = Client::new(dir.path(), &[])?;
    for (i, name) in [
        "marked", "fully", "comment", "other", "parent", "both", "loose",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("src/use{name}/Adapter.java");
        let reply = client.call(
            2 + i as i32,
            "get_file_problems",
            json!({"filePath":path, "errorsOnly":false, "timeout":90000}),
        )?;
        assert_ne!(reply["isError"], true, "{reply}");
        let errors = reply["structuredContent"]["errors"]
            .as_array()
            .expect("errors");
        let found = errors
            .iter()
            .filter(|e| e["description"].as_str().unwrap().contains("overrides"))
            .collect::<Vec<_>>();
        if matches!(name, "marked" | "fully") {
            assert_eq!(
                found,
                [&json!({
                    "severity":"WARNING", "description":"Not annotated method overrides method annotated with @NullMarked",
                    "line":5, "column":19, "lineContent":"    public String map(String input) {"
                })],
                "{path} {reply}"
            );
        } else {
            assert!(found.is_empty(), "{path} {reply}");
        }
    }
    Ok(())
}

#[test]
fn package_defaults_follow_source_root_prefixes_but_stay_inside_the_module() -> Result<()> {
    let dir = sdk_project()?;
    let mut modules = String::new();
    for name in ["one", "two"] {
        let base = dir.path().join(name);
        fs::create_dir_all(base.join("extra/remote"))?;
        modules.push_str(&format!(
            r#"<module fileurl="file://$PROJECT_DIR$/{name}/{name}.iml" filepath="$PROJECT_DIR$/{name}/{name}.iml"/>"#
        ));
        fs::write(
            base.join(format!("{name}.iml")),
            r#"<module type="JAVA_MODULE" version="4">
  <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17">
    <content url="file://$MODULE_DIR$">
      <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false" />
      <sourceFolder url="file://$MODULE_DIR$/extra" packagePrefix="api" isTestSource="false" />
    </content>
    <orderEntry type="inheritedJdk" />
    <orderEntry type="sourceFolder" forTests="false" />
  </component>
</module>"#,
        )?;
        for package in ["api.remote", "remote", "api"] {
            let folder = base.join("src").join(package.replace('.', "/"));
            fs::create_dir_all(&folder)?;
            fs::write(
                folder.join(format!("Value{name}.java")),
                format!(
                    "package {package};\npublic final class Value{name} {{\n    public String fixed() {{ return \"ok\"; }}\n}}\n"
                ),
            )?;
        }
    }
    fs::write(
        dir.path().join(".idea/modules.xml"),
        format!(
            r#"<project version="4"><component name="ProjectModuleManager"><modules>{modules}</modules></component></project>"#
        ),
    )?;
    for (folder, package) in [("extra/remote", "api.remote"), ("extra", "api")] {
        fs::write(
            dir.path()
                .join("one")
                .join(folder)
                .join("package-info.java"),
            format!("@org.jspecify.annotations.NullMarked package {package};"),
        )?;
    }
    let mut client = Client::new(dir.path(), &[])?;
    for (i, (module, folder, inferred)) in [
        ("one", "api/remote", false),
        ("one", "remote", true),
        ("one", "api", false),
        ("two", "api/remote", true),
        ("two", "remote", true),
        ("two", "api", true),
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("{module}/src/{folder}/Value{module}.java");
        let source = fs::read_to_string(dir.path().join(&path))?;
        let doc = method_info(&mut client, i as i32 + 2, &path, &source, "fixed")?;
        assert_eq!(doc.contains("_@NotNull_"), inferred, "{path} {doc}");
    }
    Ok(())
}

#[test]
fn short_annotations_need_resolved_imports_and_module_defaults_are_the_fallback() -> Result<()> {
    let dir = sdk_project()?;
    fs::write(
        dir.path().join(".idea/modules.xml"),
        r#"<project version="4"><component name="ProjectModuleManager"><modules><module fileurl="file://$PROJECT_DIR$/sample.iml" filepath="$PROJECT_DIR$/sample.iml"/></modules></component></project>"#,
    )?;
    fs::write(
        dir.path().join("sample.iml"),
        r#"<module type="JAVA_MODULE" version="4"><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17"><content url="file://$MODULE_DIR$"><sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/></content><orderEntry type="inheritedJdk"/><orderEntry type="sourceFolder" forTests="false"/></component></module>"#,
    )?;
    let path = "src/values/Status.java";
    let source = "package values;\npublic final class Status {\n    public String fixed() { return \"x\"; }\n}\n";
    fs::create_dir_all(dir.path().join("src/values"))?;
    fs::write(dir.path().join(path), source)?;
    fs::write(
        dir.path().join("src/values/package-info.java"),
        "@NullMarked package values; import org.jspecify.annotations.NullMarked;",
    )?;
    let module = dir.path().join("src/module-info.java");
    fs::write(&module, "module sample {}")?;
    let mut client = Client::new(dir.path(), &[])?;
    let doc = method_info(&mut client, 2, path, source, "fixed")?;
    assert!(doc.contains("_@NotNull_"), "{doc}");
    fs::write(
        &module,
        "@org.jspecify.annotations.NullMarked module sample {}",
    )?;
    let doc = method_info(&mut client, 3, path, source, "fixed")?;
    assert!(!doc.contains("_@NotNull_"), "{doc}");
    Ok(())
}

#[path = "return_inference/guards.rs"]
mod guards;
