//! Type holders and token boundaries in documentation links.
use super::{Result, errors, fs, missing, module, open};

#[tokio::test]
async fn parameter_types_visit_array_components_and_preserve_multiline_reference_text() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Client.java"),
        r#"package demo;
/** {@link #read(T)}
 * {@link #read(Absent[] values)}
 * {@link #read(java.util.List<Absent>)}
 * {@link #read(String label,
 *     other.Missing unknown)}
 * {@link #read(int n)}
 * {@link int}
 * {@link java.lang.Integer.TYPE}
 * {@link #toString()}
 * {@link #absent()}
 */
class Client<T> {
    public void read(T data) {}
    public void read(int n) {}
}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Client.java").await?,
        [
            missing(3, "read(Absent[] values)"),
            missing(3, "Absent"),
            missing(4, "read(java.util.List<Absent>)"),
            missing(5, "read(String label,\n *     other.Missing unknown)"),
            missing(6, "other.Missing"),
            missing(9, "java.lang.Integer.TYPE"),
            missing(11, "absent()")
        ]
    );
    Ok(())
}

#[tokio::test]
async fn throws_and_exception_check_class_references_without_reading_the_description() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Client.java"),
        r#"package demo;
class Client {
    /** @throws Absent on error
     * @exception other.Missing if invalid
     * @throws IllegalArgumentException Missing is part of the description
     */
    void read() {}
}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Client.java").await?,
        [missing(3, "Absent"), missing(4, "other.Missing"),]
    );
    Ok(())
}

#[tokio::test]
async fn a_bare_holder_can_resolve_one_lexical_member_but_not_an_overload_set() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Names.java"),
        r#"package demo;
/** {@link run} {@link run(int)} {@link mine} {@link #mix}
 * {@link mix} {@link absent} {@link #absent}
 * {@link run(String)} {@link #run(String)}
 * {@link Names.mine} {@link Names#mine}
 * {@link toString} {@link #getClass()}
 * @see mix
 * @see mine
 */
class Names {
    int mine;
    void run(int x){}
    void mix(String s){}
    void mix(int n){}
}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Names.java").await?,
        [
            missing(3, "mix"),
            missing(3, "absent"),
            missing(3, "absent"),
            missing(4, "run(String)"),
            missing(4, "run(String)"),
            missing(5, "Names.mine"),
            missing(7, "mix")
        ]
    );
    Ok(())
}

#[tokio::test]
async fn reference_holder_generic_arguments_and_signature_type_holders_are_distinct() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/References.java"),
        r#"package demo;
import java.util.List;
/** {@link List<String>#missing()} {@link List#missing()}
 * {@link List<Missing>#get(Bad)}
 * {@link Unknown<Absent>#fake()}
 * {@link #run(List<Missing>)}
 * {@link true} {@link false} {@link null} {@link void} {@link int[]}
 */
public class References { }
"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/References.java").await?,
        [
            (7, "Illegal type: 'void'".into()),
            missing(3, "missing()"),
            missing(4, "Missing"),
            missing(5, "Unknown<Absent>"),
            missing(5, "Absent"),
            missing(6, "run(List<Missing>)")
        ]
    );
    Ok(())
}

#[tokio::test]
async fn wildcards_end_the_member_token_and_leave_separate_reference_holders() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Example.java"),
        r#"package demo;
import java.util.List;
/** {@link #missing(List<?>)} {@link #run(List<? extends Object>)} {@link #run(List<?>)}
 * {@link #()} {@link Example#()} {@link #missing(Unknown?)}
 * {@link #unknown(List<? super Bad>)} {@link #missing(List<Class<?>> value)}
 * {@link #run(List<String>)} {@link #missing(String, List<String, ?>)}
 * {@link #map(java.util.Map<String,?>)} {@link #missing(X|Y)}
 */
class Example { void run(List<?> x){} void map(java.util.Map<String, ?> m){} }"#,
    )?;
    let engine = open(root)?;
    let (syntax, references): (Vec<_>, Vec<_>) = errors(&engine, "src/demo/Example.java")
        .await?
        .into_iter()
        .partition(|(_, message)| message.ends_with("expected"));
    let mut expected = Vec::new();
    for line in [3, 3, 3, 5, 5, 6, 7] {
        expected.push((line, "Identifier expected".to_owned()));
        expected.push((line, "'>' or ',' expected".to_owned()));
    }
    // The nested List<Class<...> has two unfinished argument lists.
    expected.insert(10, (5, "'>' or ',' expected".to_owned()));
    assert_eq!(syntax, expected);
    assert_eq!(
        references,
        [
            missing(3, "missing(List<"),
            missing(4, "missing(Unknown"),
            missing(4, "Unknown"),
            missing(5, "unknown(List<"),
            missing(5, "Bad"),
            missing(5, "missing(List<Class<"),
            missing(5, "value"),
            missing(6, "run(List<String>)"),
            missing(6, "missing(String, List<String, "),
            missing(7, "map(java.util.Map<String,"),
            missing(7, "missing(X"),
            missing(7, "X"),
            missing(7, "Y"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn type_holder_syntax_errors_survive_reference_suppression_and_retain_multiplicity()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    let path = "src/demo/Demo.java";
    let source = r#"package demo;
import java.util.List;
class Demo {
    /** {@link #run(List<Class<?>>)}
     * {@link #run(List<Bad|Other>)}
     * {@link #run(List<>)}
     * {@link #run(List<String>)}
     * {@link #run(List<String, ?>)}
     * {@link List<Integer>#run(List<String>)}
     */
    @SuppressWarnings("JavadocReference")
    public void showSyntax(){}
    void run(List<?> x){}
}"#;
    fs::write(root.join(path), source)?;
    let engine = open(root)?;
    let response = engine
        .call(
            "get_file_problems",
            serde_json::json!({"filePath":path,"errorsOnly":true}),
            Default::default(),
        )
        .await?;
    let errors = response["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["column"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let at = |line: usize, marker: &str| {
        1 + source.lines().nth(line - 1).unwrap().find(marker).unwrap() as u64
    };
    let ident = "Identifier expected";
    let close = "'>' or ',' expected";
    assert_eq!(
        errors,
        [
            (4, at(4, "?"), ident),
            (4, at(4, "?"), close),
            (4, at(4, "?"), close),
            (5, at(5, "|"), close),
            (6, at(6, ">"), ident),
            (8, at(8, " ?"), ident),
            (8, at(8, " ?"), close)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn quick_documentation_uses_data_elements_after_a_closed_reference_as_the_label() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    let path = "src/demo/Display.java";
    fs::write(
        root.join(path),
        r#"package demo;
import java.util.List;
class Display {
    public void work(List<String> x){}
    /** {@link #work(List<?>)} / {@link #work(List<? extends Number>) nice label} / {@link #work(List<String>)}
     * / {@link #work(List<?> arg) hello world} / {@link #missing(X|Y)} / {@link #work(List<String>) label}
     * / {@link Display#()} / {@link #()} / {@link Display#}
     */
    public void showLinks(){}
}"#,
    )?;
    let engine = open(root)?;
    let result = engine
        .call(
            "get_symbol_info",
            serde_json::json!({"filePath":path,"line":9,"column":17}),
            Default::default(),
        )
        .await?;
    let doc = result["documentation"].as_str().unwrap();
    assert!(doc.ends_with(concat!(
        "?>) / ?extendsNumber>)nice label / [`work(List)`](psi_element://demo.Display#work(java.util.List)) ",
        "/ ?>arg)hello world / |Y) / [`label`](psi_element://demo.Display#work(java.util.List)) / () / () / Display."
    )), "{doc}");
    Ok(())
}

#[tokio::test]
async fn declaration_checks_bad_characters_in_their_lexer_state() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    let path = "src/demo/Example.java";
    let source = r#"package demo;
import java.util.List;
class Example {
    /** {@link #run(List<?>)} {@link List<?>}
     * {@link List<String[]>} {@link #run(String[])}
     * {@link #run(X|Y)} {@link #run(X&Y)} {@code #run(List<?>)}
     */
    @SuppressWarnings("JavadocReference")
    void first(){}
    /** {@link #run(List<?>)} */
    @SuppressWarnings("JavadocDeclaration")
    void second(){}
}"#;
    fs::write(root.join(path), source)?;
    let engine = open(root)?;
    let result = engine
        .call(
            "lint_files",
            serde_json::json!({"files":[path],"min_severity":"warning"}),
            Default::default(),
        )
        .await?;
    let errors = result["items"][0]["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["inspectionId"] == "JavadocDeclaration")
        .map(|p| {
            assert_eq!(p["description"], "Illegal character");
            assert_eq!(p["severity"], "WARNING");
            (p["line"].as_u64().unwrap(), p["column"].as_u64().unwrap())
        })
        .collect::<Vec<_>>();
    let at = |line: usize, marker: char| {
        1 + source.lines().nth(line - 1).unwrap().find(marker).unwrap() as u64
    };
    assert_eq!(
        errors,
        [
            (4, at(4, '?')),
            (5, at(5, '[')),
            (5, at(5, ']')),
            (6, at(6, '|')),
            (6, at(6, '&'))
        ]
    );
    Ok(())
}

#[tokio::test]
async fn class_holders_use_type_arguments_but_not_member_text_in_the_label() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    let path = "src/demo/Usage.java";
    fs::write(
        root.join(path),
        r#"package demo;
import java.util.List;
import java.util.Map;
public class Usage {
    public static class Direct {}
    public static class Nested {}
    public static class Bounded {}
    public static class Qualified {}
    public static class LabelOnly {}
    public static class Ignored {}
    public static class Argument {}
    /** {@link List<Direct>} {@link List<List<Nested>>}
     * {@link List<? extends Bounded>} {@link List<demo.Usage.Qualified>}
     * {@link List<Direct>#missing(Ignored)} {@link List<?> LabelOnly}
     * {@link #missing(List<Argument>)} {@link List<>} {@link List<List<>>}
     * {@link Map<String,List<>>}
     */
    public void display(){}
}"#,
    )?;
    let engine = open(root)?;
    let result = engine
        .call(
            "lint_files",
            serde_json::json!({"files":[path],"min_severity":"warning"}),
            Default::default(),
        )
        .await?;
    let problems = result["items"][0]["problems"].as_array().unwrap();
    let unused = problems
        .iter()
        .filter(|p| {
            p["inspectionId"] == "unused"
                && p["description"].as_str().unwrap().starts_with("Class '")
        })
        .map(|p| p["line"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(unused, [9, 10, 4]);
    let syntax = problems
        .iter()
        .filter(|p| p["description"] == "Identifier expected")
        .map(|p| p["line"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(syntax, [16]);
    Ok(())
}

#[tokio::test]
async fn link_provider_resolves_type_fragments_and_splits_signature_tokens_before_parsing()
-> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, r#"<orderEntry type="inheritedJdk"/>"#)?;
    fs::write(
        root.join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="temurin21" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    let path = "src/demo/Labels.java";
    fs::write(
        root.join(path),
        r#"package demo;
import java.util.List;
import java.util.Map;
public class Labels {
    public void work(List<String> x){}
    public void two(Map<String, Integer> x){}
    /** {@link #work(List<>)} / {@link #work(List<String)} / {@link #work(java.util.List<java.lang.String>)}
     * / {@link #work(List<String)>} / {@link #two(Map<String,Integer>)} / {@link #two(Map)}
     */
    public void showLabels(){}
}"#,
    )?;
    let engine = open(root)?;
    let result = engine
        .call(
            "get_symbol_info",
            serde_json::json!({"filePath":path,"line":10,"column":17}),
            Default::default(),
        )
        .await?;
    let doc = result["documentation"].as_str().unwrap();
    let work = "[`work(List)`](psi_element://demo.Labels#work(java.util.List))";
    let expected = format!(
        "{work} / {work} / {work} / [`>`](psi_element://demo.Labels#work(java.util.List)) / two(Map) / [`two(Map)`](psi_element://demo.Labels#two(java.util.Map))"
    );
    assert!(doc.ends_with(&expected), "{doc}");
    Ok(())
}
