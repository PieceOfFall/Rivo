//! Only the Java method name inside a bound lookup is editable. External
//! strings, other overloads and unresolved arrays cannot be guessed.
use super::{Result, fs, json, rename, sample};

const API: &str = r#"package mirror;
class Api {
    public static String load(int id) { return "id-" + id; }
    public static String load(String key) { return "str-" + key; }
    private static void hidden() {}
    public static void load(boolean debug) {}
}
"#;
const CLIENT: &str = r#"package mirror;
import java.lang.reflect.Method;
public class App {
    public static void main(String[] args) throws Exception {
        String note = "load";
        Method exact = Api.class.getMethod("load", int.class);
        Method named = Class.forName("mirror.Api").getMethod("load", String.class);
        Method privateMethod = Api.class.getDeclaredMethod("hidden");
        System.out.println(note + "/" + exact.invoke(null, 8) + "/" + named.invoke(null, "a"));
    }
}
"#;

#[tokio::test]
async fn reflective_uses_navigate_and_rename_only_the_bound_method_name() -> Result<()> {
    let (root, e) = sample(&[("mirror/Api.java", API), ("mirror/App.java", CLIENT)])?;
    for (method, line) in [("load(int)", 6), ("load(String)", 7), ("hidden()", 8)] {
        let usage = e
            .call(
                "find_usages",
                json!({"symbolFqn":format!("mirror.Api.{method}")}),
                Default::default(),
            )
            .await?;
        assert_eq!(usage["total"], 1, "{usage}");
        let pos = &usage["items"][0];
        assert_eq!(pos["filePath"], "mirror/App.java", "{pos}");
        assert_eq!(pos["kind"], "MethodLookup", "{pos}");
        assert_eq!(pos["startLine"], line);
        let col = CLIENT.lines().nth(line - 1).unwrap().rfind("(\"").unwrap() + 3;
        assert_eq!(pos["startColumn"], col, "{pos}");
    }
    let impact = e
        .call(
            "analyze_impact",
            json!({"symbolFqn":"mirror.Api.load(int)"}),
            Default::default(),
        )
        .await?;
    assert!(
        impact["affected"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["symbol"] == "mirror.App.main(String[])"),
        "{impact}"
    );
    assert!(impact.to_string().contains("methodLookup"), "{impact}");
    let out = rename(
        &e,
        json!({"pathInProject":"mirror/Api.java","symbolName":"load",
        "contextSnippet":"String load(int id)","newName":"fetch","applyAutomaticRenamers":false}),
    )
    .await?;
    assert_eq!(out["ok"], true, "{out}");
    let after = CLIENT.replace("getMethod(\"load\", int", "getMethod(\"fetch\", int");
    assert_eq!(
        fs::read_to_string(root.path().join("mirror/App.java"))?,
        after
    );
    assert_eq!(
        fs::read_to_string(root.path().join("mirror/Api.java"))?,
        API.replace("load(int", "fetch(int")
    );
    let result = e
        .call(
            "execute_run_configuration",
            json!({"filePath":"mirror/App.java","line":4}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["exitCode"], 0, "{result}");
    assert!(
        result["output"]
            .as_str()
            .is_some_and(|s| s.contains("load/id-8/str-a")),
        "{result}"
    );
    Ok(())
}

#[tokio::test]
async fn reflection_with_unknown_argument_types_blocks_a_speculative_rename() -> Result<()> {
    let dynamic = r#"package mirror; class User {
    void ask(Class<?>[] args) throws Exception { Api.class.getMethod("load",args); }
}"#;
    let (root, e) = sample(&[("mirror/Api.java", API), ("mirror/User.java", dynamic)])?;
    let usages = e
        .call(
            "find_usages",
            json!({"symbolFqn":"mirror.Api.load(int)"}),
            Default::default(),
        )
        .await?;
    assert_eq!(usages["ambiguous"], 1, "{usages}");
    assert_eq!(usages["total"], 0);
    let result=rename(&e,json!({"pathInProject":"mirror/Api.java","symbolName":"load","contextSnippet":"String load(int id)",
        "newName":"fetch","applyAutomaticRenamers":false})).await?;
    assert_eq!(result["ok"], false, "{result}");
    assert_eq!(
        fs::read_to_string(root.path().join("mirror/Api.java"))?,
        API
    );
    assert_eq!(
        fs::read_to_string(root.path().join("mirror/User.java"))?,
        dynamic
    );
    Ok(())
}

#[tokio::test]
async fn unused_method_checks_distinguish_lookup_overloads_and_signature_changes_fail_closed()
-> Result<()> {
    let (_root, e) = sample(&[("mirror/Api.java", API), ("mirror/App.java", CLIENT)])?;
    let lint = e
        .call(
            "lint_files",
            json!({"files":["mirror/Api.java"],"min_severity":"warning"}),
            Default::default(),
        )
        .await?;
    let messages = lint["items"][0]["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["inspectionId"] == "unused")
        .filter_map(|p| p["description"].as_str())
        .collect::<Vec<_>>();
    assert!(
        messages.iter().any(|s| s.contains("load(boolean)")),
        "{lint}"
    );
    assert!(
        !messages.iter().any(|s| s.contains("load(int)")
            || s.contains("load(java.lang.String)")
            || s.contains("hidden()")),
        "{lint}"
    );
    let result = e
        .call(
            "preview_change_signature",
            json!({"symbolFqn":"mirror.Api.load(int)","parameters":[]}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["ok"], false, "{result}");
    assert_eq!(result["error"]["kind"], "used_parameter", "{result}");
    let added = e.call("preview_change_signature",json!({
        "symbolFqn":"mirror.Api.load(int)","parameters":[{"from":1},{"name":"quiet","type":"boolean","defaultValue":true}]
    }),Default::default()).await?;
    assert_eq!(added["ok"], false, "{added}");
    assert_eq!(added["error"]["kind"], "unsupported_caller", "{added}");
    Ok(())
}
