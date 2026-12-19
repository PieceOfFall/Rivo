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
    assert_eq!(
        errors(&engine, "src/demo/Example.java").await?,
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
