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
