//! Cross-check the public debugger tools on a suspended JVM with local
//! variables, fields, arrays, nested calls and a side-effect sentinel.
use anyhow::{Context, Result};
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

const FRAME: &str = "xdebug_get_frame_values";
const EVAL: &str = "xdebug_evaluate_expression";
const PATH: &str = "xdebug_get_value_by_path";
const WRITE: &str = "xdebug_set_variable";
const CONTROL: &str = "xdebug_control_session";

struct Paused {
    engine: Arc<Engine>,
    root: tempfile::TempDir,
}

impl Paused {
    async fn open(name: &str, line: u32, enhanced: bool) -> Result<Self> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("src/sample");
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("Watch.java"),
            include_str!("../../../../tests/fixtures/jvm/Watch.java"),
        )?;
        fs::write(
            dir.join("Range.java"),
            include_str!("../../../../tests/fixtures/jvm/Range.java"),
        )?;
        let engine = Engine::new(
            &[root.path().to_owned()],
            Config {
                profile: Profile::Development,
                enhanced,
                ..Default::default()
            },
        )?;
        let session = Self { engine, root };
        let source = format!("src/sample/{name}.java");
        let bp = session
            .call(
                "xdebug_set_breakpoints",
                json!({"breakpoints":[{"filePath":source,"line":line,"temporary":true}]}),
            )
            .await?;
        assert_eq!(bp["results"][0]["success"], true, "{bp}");
        let launch = if name == "Watch" { 27 } else { 23 };
        let result=session.call("xdebug_start_debugger_session",json!({"filePath":source,"line":launch,"programArguments":"Ada Beta","graceWaitMs":12000})).await?;
        assert_eq!(result["state"], "paused", "{result}");
        Ok(session)
    }
    async fn call(&self, name: &str, args: Value) -> Result<Value> {
        self.engine.call(name, args, Default::default()).await
    }
    async fn text(&self, name: &str, args: Value) -> Result<String> {
        Ok(self
            .call(name, args)
            .await?
            .as_str()
            .context("Expected text")?
            .to_string())
    }
    async fn stop(&self) -> Result<()> {
        self.call(CONTROL, json!({"action":"STOP"})).await?;
        Ok(())
    }
}

#[tokio::test]
async fn nearby_java_expressions_follow_frames_and_step_without_running_methods() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let p = Paused::open("Watch", 19, false).await?;
    let first = p.text(FRAME, json!({})).await?;
    assert!(
        first.contains("box.name = \"Ada\"\n")
            && first.contains("values[i] = 4\n")
            && first.contains("box.count = 12\n")
            && first.contains("args[1] = \"Beta\"\n")
            && first.ends_with("└─ args.length = 2\n"),
        "{first}"
    );
    assert!(!first.contains("args[0]") && !first.contains("box.child.count"));
    let outer = p.text(FRAME, json!({"frameIndex":1})).await?;
    assert!(
        outer.contains("box.child =  {Watch$Box@") && !outer.contains("args.length"),
        "{outer}"
    );
    let step = p
        .call(CONTROL, json!({"action":"STEP_OVER","timeout":8000}))
        .await?;
    assert_eq!(step["newPosition"]["line"], 20);
    let next = step["frameValues"].as_str().unwrap();
    assert!(
        next.contains("box.child.count = 12\n")
            && next.contains("values[i + 1] = 5\n")
            && !next.contains("box.cells ="),
        "{next}"
    );
    assert_eq!(
        p.text(PATH, json!({"path":["values[i + 1]"]})).await?,
        "values[i + 1] = 5"
    );
    assert_eq!(
        p.text(PATH, json!({"path":["box.child","count"]})).await?,
        "count = 12"
    );
    for at in 21..=23 {
        let step = p
            .call(CONTROL, json!({"action":"STEP_OVER","timeout":8000}))
            .await?;
        assert_eq!(step["newPosition"]["line"], at);
        assert!(!step["frameValues"].as_str().unwrap().contains("sideEffect"));
        assert_eq!(
            p.call(EVAL, json!({"expression":"calls"})).await?,
            "calls = 0"
        );
    }
    p.stop().await
}

#[tokio::test]
async fn selected_watches_preserve_lvalues_and_surface_individual_evaluation_failures() -> Result<()>
{
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let p = Paused::open("Watch", 21, false).await?;
    for (watch, old, new) in [
        ("values[0]", "3", "9"),
        ("box.count", "12", "27"),
        ("i", "1", "2"),
    ] {
        let actual = p
            .call(WRITE, json!({"path":[watch],"newValue":new}))
            .await?;
        assert_eq!(
            actual,
            json!({"path":[watch],"oldValue":old,"newValue":new,"applied":true})
        );
    }
    assert_eq!(p.call(PATH, json!({"path":["values","0"]})).await?, "0 = 9");
    assert_eq!(
        p.call(PATH, json!({"path":["box","count"]})).await?,
        "count = 27"
    );
    let tree = p.text(FRAME, json!({})).await?;
    assert!(tree.contains("values[i + 1] = <error: java.lang.IndexOutOfBoundsException : Invalid array range: 3 to 3>") &&
        tree.contains("values[i] = 5") && tree.contains("box.count = 27"),"{tree}");
    p.stop().await
}

#[tokio::test]
async fn strict_tree_paths_use_visible_properties_and_keep_compact_error_messages() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let p = Paused::open("Range", 9, false).await?;
    let top = p.text(FRAME, json!({"depth":1})).await?;
    assert!(
        top.contains("[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] {int[11]@")
            && top.ends_with("├─ a[2] = 3\n├─ a[3] = 4\n├─ a[1] = 2\n└─ a[4] = 5\n"),
        "{top}"
    );
    for (name, args, expected) in [
        (
            PATH,
            json!({"path":[]}),
            "Path cannot be empty. Provide at least one property name.",
        ),
        (
            PATH,
            json!({"path":["field"]}),
            "Property 'field' not found at path level 0. Available properties: [this, a, s, total, a[2], a[3], a[1], a[4]]",
        ),
        (
            PATH,
            json!({"path":["a","[8]"]}),
            "Property '[8]' not found at path level 1. Available properties: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]",
        ),
        (
            PATH,
            json!({"path":["a","length"]}),
            "Property 'length' not found at path level 1. Available properties: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]",
        ),
        (FRAME, json!({"depth":-1}), "Depth cannot be negative."),
        (
            FRAME,
            json!({"frameIndex":20}),
            "Frame index 20 out of bounds. Available frames: 0-1",
        ),
        (
            EVAL,
            json!({"expression":"i","frameIndex":-1}),
            "Frame index -1 out of bounds. Available frames: 0-1",
        ),
        (
            EVAL,
            json!({"expression":"a[-1]"}),
            "Evaluation failed: java.lang.IndexOutOfBoundsException : Invalid array index: -1",
        ),
        (
            EVAL,
            json!({"expression":"a[11]"}),
            "Evaluation failed: java.lang.IndexOutOfBoundsException : Invalid array range: 11 to 11",
        ),
        (
            EVAL,
            json!({"expression":"a[12]"}),
            "Evaluation failed: java.lang.IndexOutOfBoundsException : Invalid array index: 12",
        ),
        (
            EVAL,
            json!({"expression":"total / 0"}),
            "Evaluation failed: java.lang.ArithmeticException : / by zero",
        ),
    ] {
        let error = p.call(name, args).await.unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
    assert_eq!(p.call(PATH, json!({"path":["a[2]"]})).await?, "a[2] = 3");
    assert_eq!(p.call(PATH, json!({"path":["a","8"]})).await?, "8 = 9");
    assert_eq!(
        p.call(PATH, json!({"path":["this","field"]})).await?,
        "field = 7"
    );
    assert_eq!(
        p.call(EVAL, json!({"expression":"  "})).await?,
        "   = undefined"
    );
    let f = p.root.path().join("src/sample/Range.java");
    fs::write(
        &f,
        fs::read_to_string(&f)?.replace("total += a[2]", "total += a[9]"),
    )?;
    let changed = p.text(FRAME, json!({})).await?;
    assert!(
        !changed.contains("a[9]") && !changed.contains("a[2]"),
        "{changed}"
    );
    assert!(changed.contains("total = 3"));
    p.stop().await?;
    let extra = Paused::open("Range", 9, true).await?;
    assert_eq!(
        extra.call(PATH, json!({"path":["a","[8]"]})).await?,
        "8 = 9"
    );
    assert_eq!(
        extra.call(PATH, json!({"path":["a","length"]})).await?,
        "length = 11"
    );
    assert_eq!(
        extra.call(PATH, json!({"path":["field"]})).await?,
        "field = 7"
    );
    extra.stop().await
}

#[tokio::test]
async fn explicit_assignment_and_prefix_postfix_updates_mutate_the_selected_binding_once()
-> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let p = Paused::open("Watch", 21, false).await?;
    for (expr, expected) in [
        ("i++", "1"),
        ("--i", "1"),
        ("values[i] += 5", "9"),
        ("box.count = values[i]", "9"),
        ("box.count++", "9"),
        ("box.count", "10"),
        ("calls", "0"),
    ] {
        assert_eq!(
            p.call(EVAL, json!({"expression":expr})).await?,
            format!("{expr} = {expected}")
        );
    }
    let e = p
        .call(EVAL, json!({"expression":"box.child.child.count"}))
        .await
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "Evaluation failed: java.lang.NullPointerException"
    );
    assert_eq!(
        p.call(PATH, json!({"path":["box","count"]})).await?,
        "count = 10"
    );
    p.stop().await
}

#[tokio::test]
async fn explicit_java_construction_dispatch_casts_and_exceptions_use_the_live_vm() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let p = Paused::open("Watch", 21, false).await?;
    for (code, expected) in [
        ("new Box().count", "12"),
        ("new Watch.Box().name", "\"Ada\""),
        ("new String(args[1])", "\"Beta\""),
        (
            "new StringBuilder().append(item).append(9).toString()",
            "\"Ada9\"",
        ),
        ("new java.util.ArrayList<String>().isEmpty()", "true"),
        ("((CharSequence)item).length()", "3"),
        ("item instanceof CharSequence", "true"),
        ("((Object) box) instanceof Box", "true"),
        ("null instanceof String", "false"),
        ("args instanceof Object[]", "true"),
        ("values instanceof Object[]", "false"),
        ("values instanceof Cloneable", "true"),
        ("(int)(-1e35d)", "-2147483648"),
        ("(byte)255", "-1"),
        ("(String)null", "null"),
        ("Integer.valueOf(3).intValue()", "3"),
        ("String.valueOf((byte)12)", "\"12\""),
        ("String.class.getName()", "\"java.lang.String\""),
        ("Math.max(1,2L)", "2"),
        ("Math.abs((short)-7)", "7"),
        ("box.count = new Box().count", "12"),
        ("new Box().count++", "12"),
        ("calls", "0"),
    ] {
        let text = p
            .text(EVAL, json!({"expression":code}))
            .await
            .with_context(|| code)?;
        assert_eq!(text, format!("{code} = {expected}"));
    }
    let bad = p
        .call(EVAL, json!({"expression":"(String) (Object) box"}))
        .await
        .unwrap_err();
    assert_eq!(
        bad.to_string(),
        "Evaluation failed: Cannot cast 'sample.Watch$Box' to 'java.lang.String'"
    );
    for (code, prefix) in [
        ("new Object()", " {Object@"),
        ("new Box()", " {Watch$Box@"),
        ("Box.class", "\"class sample.Watch$Box\" {Class@"),
        ("int.class", "\"int\" {Class@"),
        ("Integer.valueOf(3)", "3 {Integer@"),
        (
            "Integer.parseInt(\"bad\") + 1",
            "<error: Method threw 'java.lang.NumberFormatException: For input string: \"bad\"' exception.> {NumberFormatException@",
        ),
        (
            "new Integer(\"bad\")",
            "<error: Method threw 'java.lang.NumberFormatException: For input string: \"bad\"' exception.> {NumberFormatException@",
        ),
    ] {
        let text = p
            .text(EVAL, json!({"expression":code}))
            .await
            .with_context(|| code)?;
        assert!(
            text.starts_with(&format!("{code} = {prefix}")) && text.ends_with('}'),
            "{text}"
        );
    }
    assert_eq!(
        p.call(EVAL, json!({"expression":"item"})).await?,
        "item = \"Ada\""
    );
    p.stop().await
}

#[tokio::test]
async fn debug_array_creation_is_typed_bounded_and_keeps_the_target_intact() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let p = Paused::open("Watch", 21, false).await?;
    for (code, expected) in [
        ("new int[]{2,4,6}", "[2, 4, 6] {int[3]@"),
        ("new String[]{item,null}", "[\"Ada\", null] {String[2]@"),
        ("new int[i+1]", "[0, 0] {int[2]@"),
        ("new Object[2]", " {Object[2]@"),
        ("new Box[]{box, null}", " {Watch$Box[2]@"),
        ("new int[2][3]", " {int[2][]@"),
        ("new int[2][]", " {int[2][]@"),
        ("new int[][]{{1},{2}}", " {int[2][]@"),
        ("new String(new char[]{65,66})", "\"AB\""),
        ("new int[][]{{2,4},{6}}[0][1]", "4"),
        ("new int[2][3][1].length", "2"),
        ("new Box[]{box}[0].name", "\"Ada\""),
        ("values.clone()", "[3, 4, 5] {int[3]@"),
        ("args.clone()[1]", "\"Beta\""),
        ("String[].class", "\"class [Ljava.lang.String;\" {Class@"),
    ] {
        let text = p
            .text(EVAL, json!({"expression":code}))
            .await
            .with_context(|| code)?;
        let prefix = format!("{code} = {expected}");
        if expected.ends_with('@') {
            assert!(text.starts_with(&prefix) && text.ends_with('}'), "{text}");
        } else {
            assert_eq!(text, prefix);
        }
    }
    for code in [
        "new int[-1]",
        "new long[65537]",
        "new int[500][500]",
        "new String[]{box}",
        "args[0] = box",
        "box.name = box",
    ] {
        assert!(
            p.call(EVAL, json!({"expression":code})).await.is_err(),
            "{code}"
        );
    }
    assert!(
        p.call(WRITE, json!({"path":["args","0"],"newValue":"box"}))
            .await
            .is_err()
    );
    assert_eq!(
        p.call(PATH, json!({"path":["args","0"]})).await?,
        "0 = \"Ada\""
    );
    assert_eq!(
        p.call(PATH, json!({"path":["box","name"]})).await?,
        "name = \"Ada\""
    );
    p.stop().await
}
