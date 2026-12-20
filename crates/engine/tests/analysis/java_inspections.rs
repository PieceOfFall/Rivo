//! Check project-wide unused declarations and debugger suggestions through MCP tools.
use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, sync::Arc};
mod array_guards;
mod assignments;
mod casts;
mod common_names;
mod containers;
mod contracts;
mod control;
mod declarations;
mod discarded;
mod duplicates;
mod effects;
mod entry_points;
mod final_members;
mod guarded_reads;
mod injected_usage;
mod javadoc_tags;
mod loops;
mod nullability;
mod numeric;
mod parameter_flow;
mod registration;
mod spring_reflection;
mod strings;
mod style;
mod type_use;
mod unused_returns;
mod unused_signatures;
mod usage_cost;
mod usage_search;
mod varargs;
mod visibility;

fn workspace(files: &[(&str, &str)]) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    fs::create_dir_all(root.path().join("src/tester"))?;
    fs::create_dir(root.path().join(".idea"))?;
    fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_1_8" project-jdk-name="temurin8" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    for (name, src) in files {
        fs::write(root.path().join("src/tester").join(name), src)?;
    }
    let e = Engine::new(&[root.path().into()], Config::default())?;
    Ok((root, e))
}

fn at(rows: &[Value], id: &str) -> Vec<(u64, u64)> {
    let mut positions = rows
        .iter()
        .filter(|d| d["inspectionId"] == id)
        .map(|d| (d["line"].as_u64().unwrap(), d["column"].as_u64().unwrap()))
        .collect::<Vec<_>>();
    positions.sort_unstable();
    positions
}

async fn findings_at_level(file: &str, code: &str, level: &str) -> Result<Vec<Value>> {
    let (root, engine) = workspace(&[(&format!("{file}.java"), code)])?;
    let misc = root.path().join(".idea/misc.xml");
    fs::write(&misc, fs::read_to_string(&misc)?.replace("JDK_1_8", level))?;
    findings(&engine, file, "warning").await
}

async fn findings(e: &Arc<Engine>, file: &str, level: &str) -> Result<Vec<Value>> {
    let value = e
        .call(
            "lint_files",
            json!({"files":[format!("src/tester/{file}.java")],"min_severity":level}),
            Default::default(),
        )
        .await?;
    Ok(value["items"][0]["problems"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

#[tokio::test]
async fn logpoints_are_bound_to_the_output_stream_and_respect_filters() -> Result<()> {
    let (root, e) = workspace(&[(
        "Entry.java",
        r#"package tester;
public class Entry {
    public static void main(String[] args) {
        System.out.print("no");
        System.out.println(args.length);
        System.err.println("no");
        System.out.println();
        System.out.printf("%s", "no");
        //noinspection JavaPrintToLogpoint
        System.out.println("suppressed");
        String text = "System.out.println(0)";
        java.lang.System.out.println(text);
    }
}
"#,
    )])?;
    let diagnostics = findings(&e, "Entry", "warning").await?;
    assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    for (row, line, col) in [(&diagnostics[0], 5, 20), (&diagnostics[1], 12, 30)] {
        assert_eq!(row["inspectionId"], "JavaPrintToLogpoint");
        assert_eq!(row["severity"], "DEBUGGER_SUGGESTION");
        assert_eq!(
            row["description"],
            "'System.out.println()' call can be replaced with a logpoint"
        );
        assert_eq!(row["line"], line);
        assert_eq!(row["column"], col);
    }
    for level in ["strong_warning", "error"] {
        assert!(findings(&e, "Entry", level).await?.is_empty());
    }
    let dir = root.path().join(".idea/inspectionProfiles");
    fs::create_dir_all(&dir)?;
    fs::write(
        dir.join("Project_Default.xml"),
        r#"<profile><inspection_tool class="JavaPrintToLogpoint" enabled="false"/></profile>"#,
    )?;
    assert!(findings(&e, "Entry", "warning").await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn shadowed_system_and_overridden_contracts_are_not_ide_warnings() -> Result<()> {
    let (_root, e) = workspace(&[(
        "Entry.java",
        r#"package tester;
class System {
    static java.io.PrintStream out = java.lang.System.out;
}
public class Entry implements Runnable {
    public static void main(String[] args) {
        System.out.println("custom stream");
        new Entry().run();
    }
    @Override public void run() {}
}"#,
    )])?;
    let rows = findings(&e, "Entry", "warning").await?;
    assert!(rows.is_empty(), "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn unused_members_respect_java8_entry_points_overloads_and_overrides() -> Result<()> {
    let (_root, e) = workspace(&[
        (
            "Api.java",
            r#"package tester;
public interface Api {
    String convert(String in);
}"#,
        ),
        (
            "Use.java",
            r#"package tester;
public class Use {
    public static void main(String[] args) {
        Api api = new Demo();
        String result = api.convert("value");
        java.lang.System.out.print(result);
    }
}"#,
        ),
        (
            "Demo.java",
            r#"package tester;
public class Demo implements Api {
    public String convert(String word) { return word; }
    public String convert(int code) { return String.valueOf(code); }
    private String cache;
    private static int count(String word) { return word.length(); }
}"#,
        ),
        (
            "Abandoned.java",
            r#"package tester;
public class Abandoned {
    public int run(Api api) { return api.convert("value").length(); }
}"#,
        ),
    ])?;
    assert!(findings(&e, "Use", "warning").await?.is_empty());
    assert!(findings(&e, "Api", "warning").await?.is_empty());
    let rows = findings(&e, "Demo", "strong_warning").await?;
    assert_eq!(
        rows.iter()
            .map(|v| v["description"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "Method 'convert(int)' is never used",
            "Private field 'cache' is never used",
            "Private method 'count(java.lang.String)' is never used"
        ]
    );
    assert!(
        rows.iter()
            .all(|v| v["severity"] == "WARNING" && v["inspectionId"] == "unused")
    );
    let rows = findings(&e, "Abandoned", "warning").await?;
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(
        rows[0]["description"],
        "Method 'run(tester.Api)' is never used"
    );
    assert_eq!(rows[1]["description"], "Class 'Abandoned' is never used");
    assert!(findings(&e, "Abandoned", "error").await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn mismatch_reports_qualified_type_and_expression_before_unused_method() -> Result<()> {
    let (_root, e) = workspace(&[(
        "Wrong.java",
        "package tester;\npublic class Wrong {\n   public String run() { return 1; }\n}",
    )])?;
    let rows = findings(&e, "Wrong", "warning").await?;
    assert_eq!(
        rows[0]["description"],
        "Incompatible types. Found: 'int', required: 'java.lang.String'"
    );
    assert_eq!(rows[0]["column"], 33);
    assert_eq!(rows[1]["description"], "Method 'run()' is never used");
    assert_eq!(rows[2]["description"], "Class 'Wrong' is never used");
    Ok(())
}

#[tokio::test]
async fn abstract_and_implicitly_public_contracts_do_not_have_unused_formals() -> Result<()> {
    let (_root, engine) = workspace(&[
        (
            "Handler.java",
            r#"package tester;
public interface Handler {
    Object format(Object value, String[] args, Object cell, Object workbook);
}"#,
        ),
        (
            "Use.java",
            r#"package tester;
public class Use {
    static Object call(Handler handler) {
        return handler.format(null, null, null, null);
    }
    static int size(String[] args) {
        try { return args[0].length(); }
        catch (RuntimeException ex) { return 0; }
    }
}"#,
        ),
    ])?;
    for file in ["Handler", "Use"] {
        for row in findings(&engine, file, "warning").await? {
            let text = row["description"].as_str().unwrap();
            assert!(
                !text.starts_with("Parameter ") && text != "Variable 'ex' is never used",
                "{row}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn logpoint_suggestions_depend_on_executable_siblings_and_not_indentation() -> Result<()> {
    let body = r#"package tester;
public class PrintScope {
    void sole(String arg) {
        System.out.println(arg);
    }
    void nested(String arg) {
        if(arg.isEmpty()) System.out.println("empty");
    }
    public static void main(String[] args) {
        String a=args[0];System.out.println(a);
        System.out.println(args[0]);System.out.println(args[1]);
        java.util.Arrays.asList(args).forEach(x -> System.out.println(x));
        if(args.length>0){System.out.println("first");System.out.println("last");}
        if(args.length>1) System.out.println("then");else System.out.println("else");
        java.lang.System.out.println(new Object());
    }
}"#;
    let (_root, engine) = workspace(&[("PrintScope.java", body)])?;
    let rows = findings(&engine, "PrintScope", "warning").await?;
    let calls: Vec<_> = rows
        .iter()
        .filter(|r| r["inspectionId"] == "JavaPrintToLogpoint")
        .map(|p| (p["line"].as_u64().unwrap(), p["column"].as_u64().unwrap()))
        .collect();
    let position = |line: usize, index: usize| {
        let source = body.lines().nth(line - 1).unwrap();
        (
            line as u64,
            source.match_indices("println").nth(index).unwrap().0 as u64 + 1,
        )
    };
    assert_eq!(
        calls,
        [
            position(10, 0),
            position(11, 0),
            position(11, 1),
            position(12, 0),
            position(13, 0),
            position(14, 0),
            position(15, 0)
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn line_directives_apply_only_to_the_nearest_statement() -> Result<()> {
    let source = r#"package tester;
public class Entry {
    public void run(boolean enabled) {
        // noinspection unchecked, JavaPrintToLogpoint  reason
        System.out.println(1); System.out.println(2);
        //noinspection JavaPrintToLogpoint
        if (enabled) {
            System.out.println(3);
            System.out.print(4);
        }
        //noinspection unchecked reason JavaPrintToLogpoint
        System.out.println(5);
        //noinspection JavaPrintToLogpoint
        // An intervening comment changes the previous sibling.
        System.out.println(6);
        System.out.print(7);
    }
}"#;
    let (_root, engine) = workspace(&[("Entry.java", source)])?;
    let rows = findings(&engine, "Entry", "warning").await?;
    assert_eq!(
        at(&rows, "JavaPrintToLogpoint"),
        [(5, 43), (8, 24), (12, 20), (15, 20)]
    );
    Ok(())
}

#[tokio::test]
async fn only_the_platform_annotation_accepts_suppression_ids() -> Result<()> {
    let source = r#"package tester;
@interface SuppressWarnings { String value(); }
public class Entry {
    @SuppressWarnings("JavaPrintToLogpoint")
    public void custom() {
        System.out.println(1);
        System.out.print(2);
    }
    @java.lang.SuppressWarnings(value = {"unchecked", Ids.LOG})
    public void platform() {
        System.out.println(3);
        System.out.print(4);
    }
    @java.lang.SuppressWarnings("JavaPrint" + "ToLogpoint")
    public void expression() {
        System.out.println(5);
        System.out.print(6);
    }
    @java.lang . /* qualified annotation */ SuppressWarnings("JavaPrintToLogpoint")
    public void spaced() {
        System.out.println(7);
        System.out.print(8);
    }
}"#;
    let (_root, engine) = workspace(&[
        ("Entry.java", source),
        (
            "Ids.java",
            r#"package tester;
interface Ids { String LOG = "JavaPrint" + "ToLogpoint"; }"#,
        ),
    ])?;
    let rows = findings(&engine, "Entry", "warning").await?;
    assert_eq!(at(&rows, "JavaPrintToLogpoint"), [(6, 20), (16, 20)]);
    Ok(())
}
