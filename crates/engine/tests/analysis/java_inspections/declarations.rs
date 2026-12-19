mod members;
use super::{Result, findings, workspace};

#[tokio::test]
async fn unused_lambda_inputs_are_not_ordinary_local_variables() -> Result<()> {
    let source = r#"package tester;
import java.util.*;
public class Actions {
    public static void main(String[] args) {
        Map<String,String> values = new HashMap<>();
        values.replaceAll((key, value) -> value.trim());
        values.forEach((String k, String v) -> System.out.print(k));
        values.compute("key", (id, old) -> "new");
        int leftover = args.length;
    }
}"#;
    let (_root, engine) = workspace(&[("Actions.java", source)])?;
    let rows = findings(&engine, "Actions", "warning").await?;
    let unused: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "unused")
        .map(|p| p["description"].as_str().unwrap())
        .collect();
    assert_eq!(unused, ["Variable 'leftover' is never used"], "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn instance_main_does_not_define_a_java_eight_launcher() -> Result<()> {
    let (_root, engine) = workspace(&[
        (
            "Instance.java",
            r#"package tester;
public class Instance {
    public void main(String[] args) { System.out.print(args.length); }
}"#,
        ),
        (
            "Launcher.java",
            r#"package tester;
public class Launcher {
    public static void main(java.lang.String... args) { System.out.print(args.length); }
}"#,
        ),
        (
            "Suppressed.java",
            r#"package tester;
public class Suppressed {
    @SuppressWarnings("ConfusingMainMethod")
    public void main(String[] args) { System.out.print(args.length); }
}"#,
        ),
    ])?;
    let id = "ConfusingMainMethod";
    let rows = findings(&engine, "Instance", "warning").await?;
    let issues: Vec<_> = rows.iter().filter(|p| p["inspectionId"] == id).collect();
    assert_eq!(issues.len(), 1, "{rows:?}");
    assert_eq!(
        issues[0]["description"],
        "Method 'main()' does not have signature 'public static void main(String[])'"
    );
    assert_eq!(issues[0]["line"], 3);
    assert_eq!(issues[0]["column"], 17);
    for file in ["Launcher", "Suppressed"] {
        let rows = findings(&engine, file, "warning").await?;
        assert!(!rows.iter().any(|p| p["inspectionId"] == id), "{rows:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_terminal_void_return_can_be_removed_only_on_the_same_exit_path() -> Result<()> {
    let source = r#"package tester;
public class Returns {
    public static void main(String[] args) {
        if (args.length == 0) return;
        for(String arg:args) {
            if (arg.isEmpty()) return;
        }
        if(args.length == 1) {
            System.out.print(args[0]);
            return;
        } else return;
    }
    void suppressed() {
        //noinspection UnnecessaryReturnStatement
        return;
    }
    void notSuppressed() {
        //noinspection UnnecessaryReturn
        return;
    }
    int value() { return 42; }
}"#;
    let (_root, engine) = workspace(&[("Returns.java", source)])?;
    let rows = findings(&engine, "Returns", "warning").await?;
    let issues: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "UnnecessaryReturn")
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect();
    let message = "'return' is unnecessary as the last statement in a 'void' method";
    assert_eq!(
        issues,
        [(10, message), (11, message), (19, message)],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn terminal_returns_follow_their_own_executable_and_finally_boundaries() -> Result<()> {
    let source = r#"package tester;
public class Exits {
    Exits() {
        return;
    }
    void cleanup(String arg) {
        try {
            System.out.print(arg);
            return;
        } catch (IllegalStateException ex) {
            return;
        } finally {
            if (arg == null) return;
        }
    }
    void exec(int code) {
        Runnable callback = () -> {return;};
        callback.run();
        switch(code) {
            case 1: return;
            default: return;
        }
    }
    void effect() {
        try { if (System.nanoTime()>0) return; } finally { System.out.print("done"); }
        System.out.print("next");
    }
}"#;
    let (_root, engine) = workspace(&[("Exits.java", source)])?;
    let rows = findings(&engine, "Exits", "warning").await?;
    let issues: Vec<_> = rows
        .iter()
        .filter(|p| {
            p["inspectionId"] == "UnnecessaryReturn"
                || p["inspectionId"] == "ReturnFromFinallyBlock"
        })
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect();
    let end = "'return' is unnecessary as the last statement in a 'void' method";
    assert_eq!(
        issues,
        [
            (
                4,
                "'return' is unnecessary as the last statement in a constructor"
            ),
            (9, end),
            (11, end),
            (13, "'return' inside 'finally' block"),
            (17, end),
            (21, end)
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn console_array_conversion_uses_the_printstream_overload() -> Result<()> {
    let source = r#"package tester;
public class ArraysOut {
    public static void main(String[] args) {
        System.out.print(args);
        System.err.println(new int[args.length]);
        System.out.println(new char[]{'a'});
        System.out.println(args[0]);
        java.lang.System.out.println(java.util.Arrays.toString(args));
        java.lang.System.out.println(new char[1][]);
        //noinspection ImplicitArrayToString
        System.out.println(args);
    }
}"#;
    let (_root, engine) = workspace(&[("ArraysOut.java", source)])?;
    let rows = findings(&engine, "ArraysOut", "warning").await?;
    let issues: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "ImplicitArrayToString")
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        issues,
        [
            (4, "Implicit call to 'toString()' on array 'args'"),
            (
                5,
                "Implicit call to 'toString()' on array 'new int[args.length]'"
            ),
            (9, "Implicit call to 'toString()' on array 'new char[1][]'"),
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn pattern_references_keep_their_own_declaration_including_same_named_field_reads()
-> Result<()> {
    use super::findings_at_level;
    for (file, source, expected) in [
        (
            "Names",
            include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/Names.java"),
            &[(5, 40), (8, 36)][..],
        ),
        (
            "Cases",
            include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/Cases.java"),
            &[(6, 63), (7, 68), (14, 64)][..],
        ),
        (
            "Hide",
            include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/Hide.java"),
            &[(23, 36)][..],
        ),
        (
            "Bindings",
            include_str!(
                "../../../../../tests/fixtures/navigation/pattern-inspections/Bindings.java"
            ),
            &[(4, 40), (10, 36)][..],
        ),
    ] {
        let rows = findings_at_level(file, source, "JDK_17").await?;
        let mut unused: Vec<_> = rows
            .iter()
            .filter(|p| {
                p["inspectionId"] == "unused"
                    && p["description"].as_str().is_some_and(|s| {
                        s.starts_with("Pattern variable '") && s.ends_with("' is never used")
                    })
            })
            .map(|p| (p["line"].as_u64().unwrap(), p["column"].as_u64().unwrap()))
            .collect();
        unused.sort_unstable();
        assert_eq!(unused, expected, "{file}: {rows:#?}");
        assert!(
            !rows
                .iter()
                .any(|p| p["description"] == "Variable 'text' is never used"),
            "{file}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn hidden_fields_must_be_visible_from_the_lexical_class_and_static_context() -> Result<()> {
    let rows = super::findings_at_level(
        "Hide",
        include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/Hide.java"),
        "JDK_17",
    )
    .await?;
    assert_eq!(
        super::at(&rows, "PatternVariableHidesField"),
        [(10, 72), (13, 83), (14, 72), (16, 76), (20, 76)],
        "{rows:#?}"
    );
    for row in rows
        .iter()
        .filter(|p| p["inspectionId"] == "PatternVariableHidesField")
    {
        assert!(
            row["description"]
                .as_str()
                .unwrap()
                .ends_with("hides field in class 'Hide'"),
            "{row}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn narrow_field_scope_only_counts_references_bound_to_the_field() -> Result<()> {
    let rows = super::findings_at_level(
        "Data",
        include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/Data.java"),
        "JDK_17",
    )
    .await?;
    assert_eq!(
        super::at(&rows, "FieldCanBeLocal"),
        [(3, 20), (5, 20), (6, 20), (7, 20)],
        "{rows:#?}"
    );
    assert_eq!(
        super::at(&rows, "PatternVariableHidesField"),
        [(8, 61), (9, 61), (10, 63), (12, 62)]
    );
    let rows = super::findings_at_level(
        "Usages",
        include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/Usages.java"),
        "JDK_17",
    )
    .await?;
    assert!(super::at(&rows, "FieldCanBeLocal").is_empty(), "{rows:#?}");
    assert!(
        rows.iter().any(|p| p["inspectionId"] == "unused"
            && p["description"] == "Private field 'text' is never used"),
        "{rows:#?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_pattern_value_can_be_dead_even_when_the_variable_is_used() -> Result<()> {
    let rows = super::findings_at_level(
        "Cases",
        include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/Cases.java"),
        "JDK_17",
    )
    .await?;
    assert_eq!(
        super::at(&rows, "UnusedAssignment"),
        [(11, 60), (11, 66), (12, 60)],
        "{rows:#?}"
    );
    let rows = super::findings_at_level(
        "Bindings",
        include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/Bindings.java"),
        "JDK_17",
    )
    .await?;
    assert_eq!(
        super::at(&rows, "UnusedAssignment"),
        [(18, 36)],
        "{rows:#?}"
    );
    assert!(
        rows.iter()
            .any(|p| p["description"] == "The value of pattern variable 'text' is never used")
    );
    Ok(())
}

#[tokio::test]
async fn field_scope_checks_reads_before_writes_across_control_flow_and_initializers() -> Result<()>
{
    let rows = super::findings_at_level(
        "Fields",
        include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/Fields.java"),
        "JDK_17",
    )
    .await?;
    assert_eq!(
        super::at(&rows, "FieldCanBeLocal"),
        [
            (4, 17),
            (5, 17),
            (8, 17),
            (11, 17),
            (12, 17),
            (14, 17),
            (16, 17),
            (20, 17)
        ],
        "{rows:#?}"
    );
    let rows = super::findings_at_level(
        "More",
        include_str!("../../../../../tests/fixtures/navigation/pattern-inspections/More.java"),
        "JDK_17",
    )
    .await?;
    assert_eq!(
        super::at(&rows, "FieldCanBeLocal"),
        [
            (3, 17),
            (4, 17),
            (5, 17),
            (9, 20),
            (10, 17),
            (11, 24),
            (12, 23)
        ],
        "{rows:#?}"
    );
    Ok(())
}
