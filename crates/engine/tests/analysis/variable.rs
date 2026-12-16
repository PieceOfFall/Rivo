use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

const SOURCE: &str = include_str!("../../../../tests/fixtures/variable/Entry.java");

fn project(source: &str, profile: Profile) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("Entry.java"), source)?;
    fs::write(
        root.path().join("pom.xml"),
        "<project><properties><maven.compiler.release>8</maven.compiler.release></properties></project>",
    )?;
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

fn select(source: &str, text: &str, name: &str) -> Value {
    let start = source.find(text).unwrap();
    let position = |byte| {
        let prefix = &source[..byte];
        (
            prefix.lines().count(),
            prefix.rsplit('\n').next().unwrap().encode_utf16().count() + 1,
        )
    };
    let (line, column) = position(start);
    let (end_line, end_column) = position(start + text.len());
    json!({"filePath":"Entry.java", "startLine":line, "startColumn":column,
        "endLine":end_line, "endColumn":end_column, "newName":name})
}

async fn preview(engine: &Arc<Engine>, req: &Value) -> Result<Value> {
    engine
        .call("preview_extract_variable", req.clone(), Default::default())
        .await
}

async fn apply(engine: &Arc<Engine>, req: &Value, plan: &Value) -> Result<Value> {
    let mut args = req.clone();
    args["planId"] = plan["planId"].clone();
    engine
        .call("extract_variable", args, Default::default())
        .await
}

#[tokio::test]
async fn extract_only_the_selected_occurrence_recheck_its_binding_and_keep_line_endings()
-> Result<()> {
    let source = SOURCE.replace('\n', "\r\n");
    let (dir, engine) = project(&source, Profile::Development)?;
    let file = dir.path().join("Entry.java");
    let req = select(&source, "compute(n)", "initial");
    let plan = preview(&engine, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    assert_eq!(plan["applied"], false);
    assert_eq!(plan["resolvedSymbol"], "demo.Entry.score(int)");
    assert_eq!(plan["variable"], json!({"name":"initial","type":"int"}));
    assert_eq!(
        plan["affects"],
        json!({"files":1,"declarations":1,"usages":1})
    );
    assert!(
        plan["diff"]
            .as_str()
            .unwrap()
            .contains("final int initial = compute(n);")
    );
    assert_eq!(fs::read_to_string(&file)?, source);
    let result = apply(&engine, &req, &plan).await?;
    assert_eq!(result["applied"], true, "{result}");
    assert_eq!(result["planId"], plan["planId"]);
    assert_eq!(
        fs::read_to_string(&file)?,
        source.replace(
            "return compute(n) + compute(n);",
            "final int initial = compute(n);\r\n        return initial + compute(n);"
        )
    );
    let rename = engine
        .call(
            "rename_refactoring",
            json!({"pathInProject":"Entry.java",
        "symbolName":"initial","newName":"selected","contextSnippet":"final int initial"}),
            Default::default(),
        )
        .await?;
    assert_eq!(rename["affects"]["usages"], 1, "{rename}");
    Ok(())
}

#[tokio::test]
async fn preview_is_read_only_and_apply_requires_the_same_snapshot_and_request() -> Result<()> {
    let (dir, read) = project(SOURCE, Profile::ReadOnly)?;
    let req = select(SOURCE, "compute(n)", "initial");
    let plan = preview(&read, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    assert!(apply(&read, &req, &plan).await.is_err());
    drop(read);
    let write = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let mut changed = req.clone();
    changed["newName"] = "changed".into();
    assert_eq!(
        apply(&write, &changed, &plan).await?["error"]["kind"],
        "stale_plan"
    );
    fs::write(dir.path().join("Other.java"), "class Other {}")?;
    assert_eq!(
        apply(&write, &req, &plan).await?["error"]["kind"],
        "stale_plan"
    );
    assert_eq!(fs::read_to_string(dir.path().join("Entry.java"))?, SOURCE);
    Ok(())
}

#[tokio::test]
async fn infer_java8_types_for_arrays_generic_returns_numeric_promotion_and_unicode() -> Result<()>
{
    let input = SOURCE.replace('\n', "\r\n");
    let (dir, engine) = project(&input, Profile::Development)?;
    let file = dir.path().join("Entry.java");
    for (expr, name, ty) in [
        ("base[0] + n * 3", "deltaValue", "int"),
        ("names.get(0).trim()", "trimmed", "String"),
        ("items.get(0)", "item", "T"),
        ("a + b", "total", "long"),
        ("text.length()", "length", "int"),
    ] {
        let text = fs::read_to_string(&file)?;
        let req = select(&text, expr, name);
        let plan = preview(&engine, &req).await?;
        assert_eq!(
            plan["variable"],
            json!({"name":name,"type":ty}),
            "{expr} {plan}"
        );
        assert_eq!(apply(&engine, &req, &plan).await?["applied"], true);
        let actual = fs::read_to_string(&file)?;
        assert!(
            actual.contains(&format!("final {ty} {name} = {expr};\r\n")),
            "{actual}"
        );
        assert_eq!(actual.matches("/* 🌿 */").count(), 1);
    }
    Ok(())
}

#[tokio::test]
async fn reject_conditional_or_reordered_work_and_context_dependent_types_without_writes()
-> Result<()> {
    let prelude = r#"class Entry {
        int field;
        int inc(){ return ++field; }
        int use(int a, int b){return a + b;}
        <T> T empty(){return null;}
        int run(boolean flag, String text) {
            "#;
    for (body, expr, error) in [
        ("return flag ? inc() : 0;", "inc()", "evaluation_order"),
        (
            "if (flag && inc() > 0) return 1; return 0;",
            "inc()",
            "evaluation_order",
        ),
        (
            "return use(inc(), text.length());",
            "text.length()",
            "evaluation_order",
        ),
        ("return field + inc();", "inc()", "evaluation_order"),
        (
            "while (inc() < 2) {} return 1;",
            "inc()",
            "evaluation_order",
        ),
        (
            "if (flag) return inc(); return 0;",
            "inc()",
            "evaluation_order",
        ),
        ("int a=inc(), b=a+1; return b;", "a+1", "evaluation_order"),
        ("return ++field;", "field", "evaluation_order"),
        ("String s=empty(); return 1;", "empty()", "unknown_type"),
        ("Integer n = null; return 1;", "null", "unknown_type"),
        ("return mystery();", "mystery()", "unknown_type"),
        ("return inc() + 2;", "nc()", "invalid_selection"),
    ] {
        let source = format!("{prelude}{body}\n}} }}");
        let (root, e) = project(&source, Profile::Development)?;
        let mut req = select(body, expr, "intermediate");
        let line = prelude.lines().count();
        let indent = prelude.rsplit('\n').next().unwrap().len();
        for key in ["startLine", "endLine"] {
            req[key] = line.into();
        }
        for key in ["startColumn", "endColumn"] {
            req[key] = (req[key].as_u64().unwrap() + indent as u64).into();
        }
        let result = preview(&e, &req).await?;
        assert_eq!(result["error"]["kind"], error, "{body} {result}");
        assert_eq!(result["applied"], false);
        assert_eq!(fs::read_to_string(root.path().join("Entry.java"))?, source);
    }
    Ok(())
}

#[tokio::test]
async fn reject_name_conflicts_declarations_and_surrogate_splits() -> Result<()> {
    let (dir, e) = project(SOURCE, Profile::Development)?;
    for (name, error) in [
        ("n", "name_conflict"),
        ("calls", "name_conflict"),
        ("class", "invalid_name"),
    ] {
        let req = select(SOURCE, "compute(n)", name);
        let result = preview(&e, &req).await?;
        assert_eq!(result["error"]["kind"], error, "{result}");
    }
    let mut broken = select(SOURCE, "🌿", "leaf");
    broken["startColumn"] = (broken["startColumn"].as_u64().unwrap() + 1).into();
    for req in [
        broken,
        select(SOURCE, "score", "wrong"),
        select(SOURCE, "return items.get(0);", "other"),
    ] {
        let result = preview(&e, &req).await?;
        assert_eq!(result["error"]["kind"], "invalid_selection", "{result}");
    }
    assert_eq!(fs::read_to_string(dir.path().join("Entry.java"))?, SOURCE);
    Ok(())
}

#[tokio::test]
async fn invocation_promotion_and_extraction_select_the_same_overload() -> Result<()> {
    let src = include_str!("../../../../tests/fixtures/variable/Promotions.java");
    let (_root, engine) = project(src, Profile::Development)?;
    for (t, lines) in [
        ("int", vec![9, 15, 16]),
        ("long", vec![10, 18]),
        ("float", vec![11]),
        ("double", vec![12]),
        ("String", vec![13]),
        ("boolean", vec![14, 17]),
    ] {
        let result = engine
            .call(
                "find_usages",
                json!({"symbolFqn":format!("Promotions.mark({t})")}),
                Default::default(),
            )
            .await?;
        let sites = result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["startLine"].as_u64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(sites, lines, "{t}: {result}");
        assert_eq!(result["ambiguous"], 0, "{t}: {result}");
    }
    Ok(())
}

#[tokio::test]
async fn reuse_visible_type_names_without_erasing_wildcard_bounds() -> Result<()> {
    let source = r#"package demo;
import java.util.List;
class Pet {}
class Entry {
    Pet lookup(){return new Pet();}
    List<Pet> list(){return null;}
    List<? extends Pet> unknown(){return null;}
    Pet pick(){return lookup();}
    List<Pet> all(){return list();}
    List<? extends Pet> some(){return unknown();}
}"#;
    let (dir, e) = project(source, Profile::Development)?;
    let path = dir.path().join("Entry.java");
    for (text, name, expected) in [
        ("lookup()", "result", "Pet"),
        ("list()", "known", "List<Pet>"),
        ("unknown()", "wild", ""),
    ] {
        let contents = fs::read_to_string(&path)?;
        let mut req = select(&contents, &format!("return {text}"), name);
        req["startColumn"] = (req["startColumn"].as_u64().unwrap() + 7).into();
        let plan = preview(&e, &req).await?;
        if expected.is_empty() {
            assert_eq!(plan["error"]["kind"], "unknown_type", "{plan}");
            assert_eq!(fs::read_to_string(&path)?, contents);
        } else {
            assert_eq!(plan["variable"]["type"], expected, "{plan}");
            assert_eq!(apply(&e, &req, &plan).await?["applied"], true);
        }
    }
    Ok(())
}
