//! Compare the PSI references collected locally with those found in other files.
use super::{Engine, Result, at, findings, workspace};
use std::sync::Arc;

async fn unused(engine: &Arc<Engine>, name: &str) -> Result<Vec<(u64, u64)>> {
    let rows = findings(engine, name, "warning").await?;
    Ok(at(&rows, "unused"))
}

#[tokio::test]
async fn static_imports_resolve_all_static_overloads_but_stars_only_name_the_owner() -> Result<()> {
    let source = "package tester;
public class Tools {
    public static class Inner {}
    public static final int FIELD = 1;
    public static void send() {}
    public static void send(int num) {System.out.print(num);}
    public void send(String val) {System.out.print(val);}
}";
    for (imports, expected) in [
        (
            "import static tester.Tools.send;",
            vec![(3, 25), (4, 29), (7, 17)],
        ),
        (
            "import static tester.Tools.*;",
            vec![(3, 25), (4, 29), (5, 24), (6, 24), (7, 17)],
        ),
        (
            "import tester.Tools;",
            vec![(3, 25), (4, 29), (5, 24), (6, 24), (7, 17)],
        ),
        (
            "import static tester.Tools.FIELD;",
            vec![(3, 25), (5, 24), (6, 24), (7, 17)],
        ),
        (
            "import tester.Tools.Inner;",
            vec![(4, 29), (5, 24), (6, 24), (7, 17)],
        ),
        (
            "import static tester.Tools.Inner;",
            vec![(4, 29), (5, 24), (6, 24), (7, 17)],
        ),
        (
            "import static elsewhere.Tools.send;",
            vec![(2, 14), (3, 25), (4, 29), (5, 24), (6, 24), (7, 17)],
        ),
    ] {
        let (_root, engine) = workspace(&[
            ("Tools.java", source),
            (
                "Observer.java",
                &format!("package other;\n{imports}\nclass Observer {{}}"),
            ),
        ])?;
        assert_eq!(unused(&engine, "Tools").await?, expected, "{imports}");
    }
    Ok(())
}

#[tokio::test]
async fn imported_inherited_methods_and_hidden_fields_are_searched_separately() -> Result<()> {
    let (_root, engine) = workspace(&[
        (
            "Parent.java",
            "package tester;
public class Parent {
    public static void both() {}
    public static void both(int n) {System.out.print(n);}
    public static void inherited() {}
    public static void hidden() {}
    public static final String FIELD = \"x\";
    public static class Inside {}
    public static void untouched() {}
    private static void inaccessible() {}
}",
        ),
        (
            "Child.java",
            "package tester;
public class Child extends Parent {
    public static void hidden() {}
    public static void both(int n) {System.out.print(n);}
    public static final String FIELD = \"y\";
}",
        ),
        (
            "Imports.java",
            "package other;
import static tester.Child.hidden;
import static tester.Child.inherited;
import static tester.Child.both;
import static tester.Child.Inside;
import static tester.Child.FIELD;
import static tester.Parent.inaccessible;
class Imports {}",
        ),
    ])?;
    assert_eq!(
        unused(&engine, "Parent").await?,
        [(7, 32), (9, 24), (10, 25)]
    );
    assert_eq!(unused(&engine, "Child").await?, []);
    Ok(())
}
