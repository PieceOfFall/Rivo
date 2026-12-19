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

macro_rules! samples {
    ($($name:literal),+ $(,)?) => {
        &[$((concat!($name, ".java"), include_str!(concat!("../../../../../tests/fixtures/inspections/usage_search/",$name,".java")))),+]
    };
}

#[tokio::test]
async fn local_doc_links_reference_types_but_do_not_keep_members_alive() -> Result<()> {
    let (_root, engine) = workspace(samples!("Local"))?;
    assert_eq!(
        unused(&engine, "Local").await?,
        [
            (5, 14),
            (6, 29),
            (8, 17),
            (9, 17),
            (10, 17),
            (11, 17),
            (12, 17),
            (13, 17),
            (14, 17),
            (15, 17),
            (16, 18),
            (18, 17)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn external_doc_references_distinguish_literals_fields_name_only_and_signatures() -> Result<()>
{
    let (_root, engine) = workspace(samples!("Members", "Site"))?;
    assert_eq!(
        unused(&engine, "Members").await?,
        [
            (5, 29),
            (7, 17),
            (12, 17),
            (13, 17),
            (16, 17),
            (18, 17),
            (21, 17),
            (23, 17)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn explicit_generic_arguments_require_equal_signatures_and_raw_arguments_use_erasure()
-> Result<()> {
    let (_root, engine) = workspace(samples!("Linked", "References", "Extra"))?;
    assert_eq!(
        unused(&engine, "Linked").await?,
        [
            (4, 17),
            (5, 17),
            (15, 17),
            (16, 18),
            (17, 17),
            (20, 17),
            (21, 17),
            (22, 17)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn link_qualifier_can_inherit_a_method_and_an_override_alone_is_not_a_usage() -> Result<()> {
    let (_root, engine) = workspace(samples!("Parent", "Subclass", "UseChild"))?;
    assert_eq!(
        unused(&engine, "Parent").await?,
        [(3, 17), (5, 17), (7, 17)]
    );
    assert_eq!(unused(&engine, "Subclass").await?, []);
    Ok(())
}

#[tokio::test]
async fn discarded_return_values_include_local_and_global_links_and_static_imports() -> Result<()> {
    let (_root, engine) = workspace(samples!("Callee", "Caller"))?;
    let rows = findings(&engine, "Callee", "warning").await?;
    assert_eq!(
        at(&rows, "UnusedReturnValue"),
        [(6, 23), (9, 23)],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn editing_only_a_consumer_replaces_both_kinds_of_usage_in_the_live_index() -> Result<()> {
    let (root, engine) = workspace(&[
        ("Client.java", "package tester; class Client {}"),
        (
            "Api.java",
            "package tester;
public class Api {
    public static void first() {}
    public static void second() {}
    public static void third() {}
}",
        ),
    ])?;
    assert_eq!(
        unused(&engine, "Api").await?,
        [(2, 14), (3, 24), (4, 24), (5, 24)]
    );
    for (source, expected) in [
        (
            "import static tester.Api.first;\n/** {@link Api#second()} */",
            vec![(5, 24)],
        ),
        (
            "import static tester.Api.third;\n/** {@code Api#second()} */",
            vec![(3, 24), (4, 24)],
        ),
        ("/** @see Api#first() */", vec![(4, 24), (5, 24)]),
        (
            "/* Api#first() */",
            vec![(2, 14), (3, 24), (4, 24), (5, 24)],
        ),
    ] {
        std::fs::write(
            root.path().join("src/tester/Client.java"),
            format!("package tester;\n{source}\nclass Client {{}}"),
        )?;
        assert_eq!(unused(&engine, "Api").await?, expected, "{source}");
    }
    Ok(())
}

#[tokio::test]
async fn super_methods_match_signatures_transitively_and_do_not_excuse_an_unrelated_overload()
-> Result<()> {
    let (_root, engine) = workspace(&[(
        "Indirect.java",
        "package tester;
public abstract class Indirect extends java.util.AbstractSet<String> {
    @Override public java.util.stream.Stream<String> parallelStream() {return null;}
    @Override public void fail() {}
    @Override public boolean remove(Object element) {return false;}
    public boolean remove(String other) {return false;}
}
abstract class Task extends java.util.concurrent.AbstractExecutorService {
    @Override public boolean isTerminated() {return false;}
    @Override public java.util.List<Runnable> shutdownNow() {return null;}
}",
    )])?;
    assert_eq!(
        unused(&engine, "Indirect").await?,
        [(2, 23), (4, 27), (6, 20), (6, 34), (8, 16)]
    );
    Ok(())
}

#[tokio::test]
async fn anonymous_implementations_find_platform_members_through_source_parents() -> Result<()> {
    let (_root, engine) = workspace(samples!("Anonymous"))?;
    assert_eq!(
        unused(&engine, "Anonymous").await?,
        [(6, 14), (7, 40), (12, 28), (12, 42)]
    );
    Ok(())
}

#[tokio::test]
async fn class_and_interface_inherited_into_a_common_subclass_share_a_signature() -> Result<()> {
    let (_root, engine) = workspace(samples!("Contract"))?;
    assert_eq!(
        unused(&engine, "Contract").await?,
        [
            (3, 10),
            (4, 18),
            (4, 35),
            (9, 7),
            (11, 17),
            (11, 32),
            (14, 26),
            (15, 17),
            (15, 33),
            (16, 24),
            (16, 38),
            (18, 24),
            (19, 7),
            (20, 24),
            (20, 38)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn strict_inspections_do_not_treat_unresolved_parents_as_confirmed_overrides() -> Result<()> {
    let (_root, engine) = workspace(samples!("Undetermined"))?;
    assert_eq!(
        unused(&engine, "Undetermined").await?,
        [(2, 14), (3, 17), (3, 33), (4, 27), (4, 47)]
    );
    Ok(())
}

#[tokio::test]
async fn a_parameterized_qualifier_preserves_the_member_type_and_both_sets_of_arguments()
-> Result<()> {
    let (_root, engine) = workspace(samples!("OuterType", "Qualified"))?;
    assert_eq!(
        unused(&engine, "OuterType").await?,
        [(4, 31), (5, 23), (8, 7), (9, 11), (12, 14), (12, 24)]
    );
    let methods = findings(&engine, "Qualified", "warning").await?;
    assert!(methods.iter().any(|row| row["description"]
        == "Method 'accept(java.lang.Integer, java.lang.String)' is never used"));
    assert!(
        !methods
            .iter()
            .any(|row| row["inspectionId"] == "unused" && row["line"] == 9),
        "{methods:?}"
    );
    Ok(())
}

#[tokio::test]
async fn simple_properties_use_static_accessors_primitive_flags_and_setter_return_types()
-> Result<()> {
    let (root, engine) = workspace(samples!("Properties"))?;
    for i in 0..13 {
        std::fs::write(
            root.path().join(format!("src/tester/Note{i}.java")),
            format!(
                "package tester; // available useful wise nice ready quick total values num\nclass Note{i} {{}}"
            ),
        )?;
    }
    assert_eq!(
        unused(&engine, "Properties").await?,
        [(2, 20), (3, 27), (4, 27), (6, 20), (7, 20), (11, 16)]
    );
    Ok(())
}

#[tokio::test]
async fn self_references_and_recursion_alone_do_not_use_a_declaration_or_forwarded_parameter()
-> Result<()> {
    let (_root, engine) = workspace(samples!("Recur"))?;
    let rows = findings(&engine, "Recur", "warning").await?;
    assert_eq!(
        at(&rows, "unused"),
        [
            (2, 14),
            (3, 18),
            (4, 16),
            (4, 30),
            (5, 17),
            (5, 27),
            (6, 18),
            (6, 38),
            (7, 19),
            (7, 38),
            (8, 23),
            (8, 39),
            (9, 15),
            (9, 28)
        ]
    );
    assert!(
        rows.iter()
            .any(|p| p["description"] == "Private inner class 'Inner' is never used")
    );
    assert!(
        rows.iter()
            .any(|p| p["description"] == "Private inner interface 'Operation' is never used")
    );
    Ok(())
}
