//! Method and constructor usage through the Java 8 project index.
use super::{Result, findings, workspace};

#[tokio::test]
async fn unused_formals_follow_signatures_and_the_specific_suppression() -> Result<()> {
    let source = r#"package tester;
public class Formals {
    public static void main(String[] args) {}
    @SuppressWarnings("ConfusingMainMethod")
    public static void main(int mode) {}
    private static void write(String text) {}
    @SuppressWarnings("unused")
    private static void hidden(String skipped) {}
    public void copy(int source) {
        Runnable task = () -> System.out.print(source);
        task.run();
    }
    @Override public boolean equals(Object other) { return false; }
}"#;
    let (_root, engine) = workspace(&[("Formals.java", source)])?;
    let rows = findings(&engine, "Formals", "warning").await?;
    let issues: Vec<_> = rows
        .iter()
        .filter_map(|p| p["description"].as_str())
        .filter(|msg| msg.starts_with("Parameter '"))
        .collect();
    assert_eq!(
        issues,
        [
            "Parameter 'mode' is never used",
            "Parameter 'text' is never used"
        ],
        "{rows:?}"
    );
    assert!(
        !rows
            .iter()
            .any(|p| p["inspectionId"] == "ConfusingMainMethod")
    );
    Ok(())
}

#[tokio::test]
async fn common_public_names_have_a_search_budget_separate_from_formals() -> Result<()> {
    let sources = (1..=10)
        .map(|i| (format!("Alternate{i}.java"), format!(
            "package tester; class Alternate{i} {{ public int compute(int x) {{ return x; }} {} }}",
            if i < 10 { "public int sample(int x) {return x;}" } else { "" }
        )))
        .collect::<Vec<_>>();
    let mut files = sources
        .iter()
        .map(|(file, src)| (file.as_str(), src.as_str()))
        .collect::<Vec<_>>();
    files.push((
        "Check.java",
        r#"package tester;
public class Check {
    public int compute(int data) { return 0; }
    private void compute() {}
    public int sample(int x) { return x; }
    void compute(long value) { System.out.print(value); }
}"#,
    ));
    let (_root, engine) = workspace(&files)?;
    let rows = findings(&engine, "Check", "warning").await?;
    let mut issues: Vec<_> = rows
        .iter()
        .filter_map(|p| p["description"].as_str())
        .filter(|p| p.contains("ethod '") || p.starts_with("Parameter '"))
        .collect();
    issues.sort_unstable();
    assert_eq!(
        issues,
        [
            "Method 'compute(long)' is never used",
            "Method 'sample(int)' is never used",
            "Parameter 'data' is never used",
            "Private method 'compute()' is never used"
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn constructors_and_method_uses_distinguish_overloads_and_delegation() -> Result<()> {
    let source = r#"package tester;
public class Health {
    public Health() { this("ok"); }
    public Health(String info) { System.out.print(info); }
    public Health(int count) {}
    private Health(boolean flag) { System.out.print(flag); }
    public static void main(String[] args) {
        new Health();
        Runnable task = () -> System.out.print("run");
        task.run();
    }
    public void run(String argument) { System.out.print(argument); }
    private void run() {}
}"#;
    let (_root, engine) = workspace(&[("Health.java", source)])?;
    let rows = findings(&engine, "Health", "warning").await?;
    let mut issues: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "unused")
        .filter_map(|p| p["description"].as_str())
        .collect();
    issues.sort_unstable();
    assert_eq!(
        issues,
        [
            "Constructor 'Health(int)' is never used",
            "Method 'run(java.lang.String)' is never used",
            "Parameter 'count' is never used",
            "Private constructor 'Health(boolean)' is never used",
            "Private method 'run()' is never used"
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn private_usage_checks_keep_nested_access_and_ignore_unrelated_external_calls() -> Result<()>
{
    let (_root, engine) = workspace(&[
        (
            "Output.java",
            r#"package tester;
public class Output {
    private void print(String[] args) { System.out.print("test"); }
    private void log(String... messages) { System.out.print(messages.length); }
    class Listener {
        void send() { log("a", "b"); }
    }
}"#,
        ),
        (
            "Client.java",
            r#"package tester;
class Client {
    void send(external.Stream sink) { sink.print(0); }
}"#,
        ),
    ])?;
    let rows = findings(&engine, "Output", "warning").await?;
    let issues: Vec<_> = rows
        .iter()
        .filter_map(|p| p["description"].as_str())
        .filter(|m| m.starts_with("Private method"))
        .collect();
    assert_eq!(
        issues,
        ["Private method 'print(java.lang.String[])' is never used"],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn single_line_method_reports_body_and_parameters_before_its_declaration() -> Result<()> {
    let source = r#"package tester;
public class Example {
    public void emit(String data) { System.out.print("log"); }
    private int checksum(String input) { return 1; }
}"#;
    let (_root, engine) = workspace(&[("Example.java", source)])?;
    let rows = findings(&engine, "Example", "warning").await?;
    let issues = rows
        .iter()
        .filter(|row| row["inspectionId"] == "unused")
        .map(|row| row["description"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        issues,
        [
            "Parameter 'data' is never used",
            "Method 'emit(java.lang.String)' is never used",
            "Parameter 'input' is never used",
            "Private method 'checksum(java.lang.String)' is never used",
            "Class 'Example' is never used",
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn constructor_references_select_the_functional_target_and_leave_others_unused() -> Result<()>
{
    let (_root, engine) = workspace(&[
        (
            "Overload.java",
            r#"package tester;
public class Overload {
    public Overload(int count) { System.out.print(count); }
    public Overload(String name) { System.out.print(name); }
    public Overload() { this("taken"); }
}"#,
        ),
        (
            "Box.java",
            r#"package tester;
public class Box<T> {
    public Box(T first) { System.out.print(first); }
    public Box(int length) { System.out.print(length); }
}"#,
        ),
        (
            "Only.java",
            "package tester; public class Only {public Only(long id){ System.out.print(id); }}",
        ),
        (
            "Use.java",
            r#"package tester;
class Use {
    java.util.function.IntFunction<Overload> byId = Overload::new;
    java.util.function.Function<String,Box<String>> byName = Box<String>::new;
    void log(Only only) { System.out.print(only); }
}"#,
        ),
    ])?;
    for (file, expected) in [
        ("Overload", vec!["Constructor 'Overload()' is never used"]),
        ("Box", vec!["Constructor 'Box(int)' is never used"]),
        ("Only", vec![]),
    ] {
        let rows = findings(&engine, file, "warning").await?;
        let issues: Vec<_> = rows
            .iter()
            .filter(|p| p["inspectionId"] == "unused")
            .filter_map(|p| p["description"].as_str())
            .collect();
        assert_eq!(issues, expected, "{file}: {rows:?}");
    }
    Ok(())
}

#[tokio::test]
async fn object_contracts_are_distinct_from_overloads_and_plain_annotations() -> Result<()> {
    let (_root, engine) = workspace(&[(
        "Contract.java",
        r#"package tester;
public class Contract {
    public boolean equals(Object other) {return false;}
    public int hashCode() {return 1;}
    public String toString() {return "name";}
    public boolean equals(int n) {return n==0;}
    @Deprecated public void retire(int data) {}
    public static class Member {
        Member() { System.out.print("nested"); }
    }
}"#,
    )])?;
    let rows = findings(&engine, "Contract", "warning").await?;
    let mut issues: Vec<_> = rows
        .iter()
        .filter(|row| row["inspectionId"] == "unused")
        .filter_map(|row| row["description"].as_str())
        .collect();
    issues.sort_unstable();
    assert_eq!(
        issues,
        [
            "Class 'Member' is never used",
            "Constructor 'Member()' is never used",
            "Method 'equals(int)' is never used",
            "Parameter 'data' is never used"
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn enhanced_constructor_injection_recognizes_imports_and_keeps_custom_annotations_opaque()
-> Result<()> {
    let (root, _) = workspace(&[
        (
            "Wired.java",
            r#"package tester;
import javax.inject.Inject;
public class Wired {
    @Inject public Wired(String input) { System.out.print(input); }
}"#,
        ),
        (
            "Managed.java",
            r#"package tester;
public class Managed {
    @external.Inject public Managed(String input) { System.out.print(input); }
}"#,
        ),
    ])?;
    // The IDEA path is tested independently with the recorded warnings
    // for both unresolved and source-defined constructor annotations.
    let engine = rivo_engine::Engine::new(
        &[root.path().into()],
        rivo_engine::Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    for (file, expected) in [("Wired", 2), ("Managed", 0)] {
        let rows = findings(&engine, file, "warning").await?;
        assert_eq!(
            rows.iter()
                .filter(|p| p["inspectionId"] == "unused")
                .count(),
            expected,
            "{rows:?}"
        );
    }
    Ok(())
}
