use super::*;

const REFS: &str = include_str!("../../../../../tests/fixtures/method_reference/Entry.java");

#[tokio::test]
async fn method_references_use_sam_inputs_and_bound_receivers_for_overloads() -> Result<()> {
    let (_dir, e) = fixture(REFS, true)?;
    for (symbol, lines) in [
        ("text()", vec![22, 25, 31, 32, 34, 37, 37]),
        ("text(String)", vec![23, 26]),
        ("text(int)", vec![24, 27]),
        ("create(String)", vec![28]),
        ("create(int)", vec![29]),
        ("present()", vec![30, 33]),
    ] {
        let name = format!("sample.Message.{symbol}");
        let result = e
            .call("find_usages", json!({"symbolFqn":name}), Default::default())
            .await?;
        let actual: Vec<_> = result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["startLine"].as_u64().unwrap())
            .collect();
        assert_eq!(actual, lines, "{symbol} {result}");
        assert_eq!(result["ambiguous"], 0, "{symbol} {result}");
    }
    Ok(())
}

#[tokio::test]
async fn method_reference_rename_can_change_one_overload_in_both_modes() -> Result<()> {
    for enhanced in [false, true] {
        let (root, e) = fixture(REFS, enhanced)?;
        let result = change(&e, "text", "renderCode", "String text(int suffix)").await?;
        assert_eq!(result["applied"], true, "{result}");
        assert_eq!(result["affects"]["usages"], 2);
        let changed = fs::read_to_string(root.path().join("Scope.java"))?;
        assert_eq!(
            changed,
            REFS.replace("String text(int", "String renderCode(int")
                .replace("multiply = first::text", "multiply = first::renderCode")
                .replace("number = Message::text", "number = Message::renderCode")
        );
    }
    Ok(())
}

#[tokio::test]
async fn javac_style_target_types_follow_cast_assignment_return_and_generic_calls() -> Result<()> {
    let source = r#"import java.util.function.*;
class Entry {
    static String tag(String s){return s;}
    static String tag(int i){return "";}
    static String tag(Object o){return "";}
    static IntFunction<String> supply(){return Entry::tag;}
    static <T> void register(T t, Function<T, String> f){}
    void setup(){
        Function<String,String> f;
        f = Entry::tag;
        Object obj = (IntFunction<String>) Entry::tag;
        register("data", Entry::tag);
        register(new Object(), Entry::tag);
    }
}"#;
    let (_root, e) = fixture(source, true)?;
    assert_eq!(usage_lines(&e, "Entry.tag(int)").await?, [6, 11]);
    assert_eq!(usage_lines(&e, "Entry.tag(String)").await?, [10, 12]);
    assert_eq!(usage_lines(&e, "Entry.tag(Object)").await?, [13]);
    Ok(())
}

#[tokio::test]
async fn unresolved_targets_never_guess_overloads_and_preserve_source() -> Result<()> {
    let source = "class A { void log(int x) {} void log(String s) {} void run(Unknown u){ u.accept(this::log); } }";
    let (dir, e) = fixture(source, true)?;
    let output = change(&e, "log", "renamed", "void log(int x)").await?;
    assert_eq!(output["applied"], false, "{output}");
    assert_eq!(fs::read_to_string(dir.path().join("Scope.java"))?, source);
    Ok(())
}
