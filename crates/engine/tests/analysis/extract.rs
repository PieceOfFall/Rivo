use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

fn fixture(source: &str, profile: Profile) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("A.java"), source)?;
    let engine = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            profile,
            ..Default::default()
        },
    )?;
    Ok((root, engine))
}

fn selection(start: usize, end: usize, name: &str) -> Value {
    json!({"filePath":"A.java","startLine":start,"endLine":end,"newName":name})
}

async fn preview(engine: &Arc<Engine>, request: &Value) -> Result<Value> {
    engine
        .call(
            "preview_extract_method",
            request.clone(),
            Default::default(),
        )
        .await
}

async fn apply(engine: &Arc<Engine>, request: &Value, plan: &Value) -> Result<Value> {
    let mut args = request.clone();
    args["planId"] = plan["planId"].clone();
    engine
        .call("extract_method", args, Default::default())
        .await
}

#[tokio::test]
async fn extracts_block_with_one_declared_result_and_indexes_the_new_call() -> Result<()> {
    let source = r#"package demo;
class A {
    int scale;
    int calculate(int base, int[] counts) {
        int offset = base + 2;
        // 😀 Read the array once
        int total = 0;
        for (int n : counts) {
            if (n < 0) continue;
            total += n * this.scale + offset;
        }
        return total + base;
    }
}
"#
    .replace('\n', "\r\n");
    let (root, engine) = fixture(&source, Profile::Development)?;
    let req = selection(6, 11, "sum");
    let plan = preview(&engine, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    assert_eq!(plan["resolvedSymbol"], "demo.A.calculate(int,int[])");
    assert_eq!(plan["newSignature"], "demo.A.sum(int[],int)");
    assert_eq!(
        plan["parameters"],
        json!([{"name":"counts","type":"int[]"},{"name":"offset","type":"int"}])
    );
    assert_eq!(
        plan["output"],
        json!({"kind":"declaration","name":"total","type":"int"})
    );
    assert_eq!(plan["applied"], false);
    assert!(
        plan["diff"]
            .as_str()
            .unwrap()
            .contains("int total = sum(counts, offset);")
    );
    let path = root.path().join("A.java");
    assert_eq!(fs::read_to_string(&path)?, source);
    let result = apply(&engine, &req, &plan).await?;
    assert_eq!(result["applied"], true, "{result}");
    let changed = fs::read_to_string(path)?;
    assert!(
        changed.contains("private int sum(int[] counts, int offset) {\r\n        // 😀"),
        "{changed}"
    );
    assert!(changed.contains("        return total;\r\n    }\r\n}"));
    assert_eq!(changed.matches("total +=").count(), 1);
    assert!(!changed.replace("\r\n", "").contains('\n'));
    let refs = engine
        .call(
            "find_usages",
            json!({"symbolFqn":"demo.A.sum(int[],int)"}),
            Default::default(),
        )
        .await?;
    assert_eq!(refs["total"], 1, "{refs}");
    Ok(())
}

#[tokio::test]
async fn updates_external_values_and_leaves_object_mutation_in_place() -> Result<()> {
    let src = "class A {\n    static int bump(int n, int... a) {\n        if (n != 0) n += a[0]++;\n        return n;\n    }\n}\n";
    let (_root, engine) = fixture(src, Profile::Development)?;
    let plan = preview(&engine, &selection(3, 3, "increment")).await?;
    assert_eq!(
        plan["output"],
        json!({"kind":"assignment","name":"n","type":"int"}),
        "{plan}"
    );
    let diff = plan["diff"].as_str().unwrap();
    assert!(
        diff.contains("private static int increment(int n, int[] a)"),
        "{diff}"
    );
    assert!(diff.contains("n = increment(n, a);"));
    assert!(diff.contains("return n;"));
    let plan = preview(&engine, &selection(3, 4, "compute")).await?;
    assert_eq!(
        plan["output"],
        json!({"kind":"return","type":"int"}),
        "{plan}"
    );
    assert!(
        plan["diff"]
            .as_str()
            .unwrap()
            .contains("return compute(n, a);")
    );
    Ok(())
}

#[tokio::test]
async fn preserves_generic_bounds_checked_exceptions_and_multiple_returns() -> Result<()> {
    let src = r#"class A {
    static <T extends CharSequence> T read(T value, java.io.Reader in) throws java.io.IOException {
        if (in.read() < 0) return null;
        return value;
    }
}"#;
    let (_root, engine) = fixture(src, Profile::Development)?;
    let req = selection(3, 4, "sample");
    let plan = preview(&engine, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    let diff = plan["diff"].as_str().unwrap();
    assert!(diff.contains("private static <T extends CharSequence> T sample(java.io.Reader in, T value) throws java.io.IOException"),"{diff}");
    assert!(diff.contains("return A.<T>sample(in, value);"));
    assert_eq!(apply(&engine, &req, &plan).await?["applied"], true);
    Ok(())
}

#[tokio::test]
async fn columns_count_utf16_and_stop_before_the_next_statement() -> Result<()> {
    let prefix = "class A { void f(int[] a) { String s = \"😀\"; ";
    let selected = "a[0] += s.length();";
    let src = format!("{prefix}{selected} a[1]++; }} }}");
    let (root, engine) = fixture(&src, Profile::Development)?;
    let mut req = selection(1, 1, "update");
    let col = prefix.encode_utf16().count() + 1;
    req["startColumn"] = col.into();
    req["endColumn"] = (col + selected.encode_utf16().count()).into();
    let plan = preview(&engine, &req).await?;
    assert_eq!(
        plan["output"],
        json!({"kind":"void","type":"void"}),
        "{plan}"
    );
    assert_eq!(apply(&engine, &req, &plan).await?["applied"], true);
    let out = fs::read_to_string(root.path().join("A.java"))?;
    assert!(out.contains("update(a, s); a[1]++;"), "{out}");
    assert!(out.contains("private void update(int[] a, String s)"));
    Ok(())
}

#[tokio::test]
async fn rejects_multiple_live_outputs_missing_scope_and_escaping_control() -> Result<()> {
    for (body, start, end, name, kind) in [
        ("return n;", 3, 4, "closing", "invalid_selection"),
        (
            "int a = n;\nint b = n*2;\nreturn a+b;",
            3,
            4,
            "two",
            "multiple_outputs",
        ),
        (
            "if (n<0) return 1;\nreturn n;",
            3,
            3,
            "early",
            "control_flow",
        ),
        (
            "while (n>0) {\nif (n<3) break;\nn--;\n}\nreturn n;",
            4,
            4,
            "exit",
            "control_flow",
        ),
        (
            "int i =\nn + 1;\nreturn i;",
            3,
            3,
            "part",
            "invalid_selection",
        ),
        ("n += 10;\nreturn n;", 3, 3, "f", "name_conflict"),
        ("n += 10;\nreturn n;", 3, 3, "yield", "invalid_name"),
        ("n += 10;\nreturn n;", 3, 3, "bad()", "invalid_name"),
        (
            "int t;\nt = n + 1;\nreturn t;",
            4,
            4,
            "init",
            "uninitialized_input",
        ),
        (
            "try {\nn++;\n} finally { System.out.println(n); }\nreturn n;",
            4,
            4,
            "change",
            "control_flow",
        ),
        (
            "var v = String.valueOf(n);\nreturn v.length();",
            3,
            3,
            "value",
            "unsupported_type",
        ),
        ("// only\nreturn n;", 3, 3, "empty", "invalid_selection"),
        (
            "int a = 0;\nwhile (true) { a++; }",
            4,
            4,
            "forever",
            "control_flow",
        ),
        (
            "Runnable r = () -> System.out.println(n);\nr.run();\nreturn n;",
            3,
            3,
            "defer",
            "unsupported_scope",
        ),
    ] {
        let src = format!("class A {{\nint f(int n) {{\n{body}\n}}\n}}\n");
        let (dir, engine) = fixture(&src, Profile::Development)?;
        let req = selection(start, end, name);
        let out = preview(&engine, &req).await?;
        assert_eq!(out["error"]["kind"], kind, "{body} {out}");
        assert_eq!(out["applied"], false);
        assert!(out.get("planId").is_none());
        assert_eq!(fs::read_to_string(dir.path().join("A.java"))?, src);
    }
    Ok(())
}

#[tokio::test]
async fn read_only_preview_and_apply_recheck_source_request_and_module_release() -> Result<()> {
    let src = "class A {\n    int f(int n) {\n        return n + 1;\n    }\n}\n";
    let (root, ro) = fixture(src, Profile::ReadOnly)?;
    let req = selection(3, 3, "addOne");
    let pom = root.path().join("pom.xml");
    let descriptor = |v: &str| {
        format!(
            "<project><modelVersion>4.0.0</modelVersion><artifactId>demo</artifactId><properties><maven.compiler.release>{v}</maven.compiler.release></properties></project>"
        )
    };
    fs::write(&pom, descriptor("8"))?;
    let plan = preview(&ro, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    assert_eq!(plan["planId"].as_str().unwrap().len(), 64);
    assert!(apply(&ro, &req, &plan).await.is_err());
    let dev = Engine::new(
        &[root.path().to_owned()],
        Config {
            profile: Profile::Development,
            enhanced: true,
            ..Default::default()
        },
    )?;
    assert_eq!(
        apply(&dev, &selection(3, 3, "next"), &plan).await?["error"]["kind"],
        "stale_plan"
    );
    fs::write(&pom, descriptor("21"))?;
    assert_eq!(
        apply(&dev, &req, &plan).await?["error"]["kind"],
        "stale_plan"
    );
    let fresh = preview(&dev, &req).await?;
    fs::write(root.path().join("B.java"), "class B {}")?;
    assert_eq!(
        apply(&dev, &req, &fresh).await?["error"]["kind"],
        "stale_plan"
    );
    assert_eq!(fs::read_to_string(root.path().join("A.java"))?, src);
    let plan = preview(&ro, &req).await?;
    assert_eq!(apply(&dev, &req, &plan).await?["applied"], true);
    Ok(())
}

#[tokio::test]
async fn follows_existing_blank_lines_indent_tabs_and_opening_braces() -> Result<()> {
    for (brace, tail) in [(" {", "\n\n}"), ("\n\t{", "\n}")] {
        let src = format!("class A {{\n\tint value(int n){brace}\n\t\treturn n + 1;\n\t}}{tail}\n");
        let line = if brace.contains('\n') { 4 } else { 3 };
        let (dir, e) = fixture(&src, Profile::Development)?;
        let req = selection(line, line, "next");
        let result = apply(&e, &req, &preview(&e, &req).await?).await?;
        assert_eq!(result["applied"], true, "{result}");
        let out = fs::read_to_string(dir.path().join("A.java"))?;
        assert_eq!(
            out,
            format!(
                "class A {{\n\tint value(int n){brace}\n\t\treturn next(n);\n\t}}\n\n\tprivate int next(int n){brace}\n\t\treturn n + 1;\n\t}}{tail}\n"
            )
        );
    }
    Ok(())
}
