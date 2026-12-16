//! Exercise the converter through the same protocol entry as an MCP client.
use super::{Fixture, Result, compiler, json};

#[tokio::test]
async fn java8_standalone_types_have_the_observed_kotlin_api_and_expression_shapes() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    let cases = [
        (
            "Choice",
            "public class Choice { public int abs(int n) { return n < 0 ? -n : n; } }",
            r#"class Choice {
    fun abs(n: Int): Int {
        return if (n < 0) -n else n
    }
}"#,
        ),
        (
            "Label",
            "public class Label { private final String text; public Label(String text) {this.text=text;} public String getText(){return text;} }",
            "class Label(val text: String?)",
        ),
        (
            "Names",
            r#"public class Names { public String greet(String name){return "Hi " + name.trim();}}"#,
            r#"class Names {
    fun greet(name: String): String {
        return "Hi " + name.trim { it <= ' ' }
    }
}"#,
        ),
        (
            "Flags",
            "public final class Flags {public static final int READY=2; public static boolean ready(int v){return v==READY;} }",
            r#"object Flags {
    const val READY: Int = 2
    fun ready(v: Int): Boolean {
        return v == READY
    }
}"#,
        ),
        (
            "Totals",
            "public final class Totals { public int sum(int[] nums){int n=0; for(int x:nums) n+=x;return n;} }",
            r#"class Totals {
    fun sum(nums: IntArray): Int {
        var n = 0
        for (x in nums) n += x
        return n
    }
}"#,
        ),
        (
            "Counter",
            "public class Counter {private int count; public void add(){count++;} public int getCount(){return count;}}",
            r#"class Counter {
    var count: Int = 0
        private set

    fun add() {
        count++
    }
}"#,
        ),
    ];
    let mut paths = vec![];
    for (name, java, _) in cases {
        f.put(
            &format!("{name}.java"),
            &format!("package demo;\n\n{java}\n"),
        )?;
        paths.push(format!("src/demo/{name}.java"));
    }
    let report = f
        .convert(json!({"file_paths":paths,"fix_external_usages":false}))
        .await?;
    assert_eq!(report["errors"], json!([]), "{report}");
    let mut mismatches = vec![];
    for (name, _, expected) in cases {
        let actual = f.read(&format!("{name}.kt"))?;
        if actual != format!("package demo\n\n{expected}\n") {
            mismatches.push((name, actual));
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:#?}");
    Ok(())
}
