//! Binding in enclosing classes, implicit declarations and super signatures.
use super::{Result, errors, fs, missing, module, open};

#[tokio::test]
async fn doc_super_signatures_only_filter_immediate_supers_of_visited_candidates() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Chain.java"),
        r#"package demo;
class Base<A> { public void apply(A a) {} }
class Mid<B> extends Base<B> { public void apply(B b) {} }
class Leaf<C> extends Mid<C> { public void apply(C c) {} }
/** {@link #apply(String)} {@link #apply(Object)} {@link #apply(Long)} */
class One extends Base<String> {}
/** {@link #apply(String)} {@link #apply(Object)} {@link #apply(Long)} */
class Two extends Mid<String> {}
/** {@link #apply(String)} {@link #apply(Object)} {@link #apply(Long)} */
class Three extends Leaf<String> {}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Chain.java").await?,
        [
            missing(5, "apply(Object)"),
            missing(5, "apply(Long)"),
            missing(7, "apply(Object)"),
            missing(7, "apply(Long)"),
            missing(9, "apply(Long)"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn enums_inherit_from_their_parameterized_base_and_declare_two_implicit_methods() -> Result<()>
{
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Phase.java"),
        r#"package demo;
/** {@link #name()} {@link #ordinal()} {@link #compareTo(Phase)}
 * {@link #values()} {@link #valueOf(String)} {@link #valueOf(Object)}
 * {@link #compareTo(Enum)} {@link #compareTo(Object)}
 * {@link #values(int)} {@link #name(int)} {@link #READY}
 */
enum Phase { READY, BUSY }"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Phase.java").await?,
        [
            missing(3, "valueOf(Object)"),
            missing(4, "compareTo(Enum)"),
            missing(4, "compareTo(Object)"),
            missing(5, "values(int)"),
            missing(5, "name(int)"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn nested_qualifiers_search_enclosing_classes_and_super_includes_implicit_object()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Names.java"),
        r#"package demo;
/** {@link Inner#outer()} {@link Names.Inner#id}
 * {@link Inner#missing()} {@link Names.Inner#outer(int)}
 * {@link super#equals(Object)} {@link this#outer()}
 * {@link #<again>()} {@link #<init>()} {@link #<Names>}
 * {@link java.base/java.lang.Missing} {@link Missing[]}
 */
class Names {
    int id;
    static class Inner {}
    void outer(){}
    void again(){}
}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Names.java").await?,
        [
            missing(3, "missing()"),
            missing(3, "outer(int)"),
            missing(5, "init"),
            missing(6, "java.lang.Missing"),
            missing(6, "Missing"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn record_canonical_constructor_and_accessors_follow_the_component_list() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    let path = root.join("app.iml");
    fs::write(
        &path,
        fs::read_to_string(&path)?.replace("JDK_1_8", "JDK_17"),
    )?;
    fs::write(
        root.join("src/demo/Point.java"),
        r#"package demo;
/** {@link #Point(int, String)} {@link #Point()} {@link #Point(String, int)}
 * {@link #x} {@link #x()} {@link #x(int)}
 * {@link #label()} {@link #absent}
 */
public record Point(int x, String label) {}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Point.java").await?,
        [
            missing(2, "Point(String, int)"),
            missing(3, "x(int)"),
            missing(4, "absent"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn protected_object_methods_are_accessible_even_when_excluded_from_interface_candidates()
-> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Names.java"),
        r#"package demo;
/** {@link #clone()} {@link #toString()} {@link Object#clone()} */
interface Names {}
/** {@link #clone()} {@link Object#clone()} {@link #clone(int)} */
enum Value { ACTIVE }
"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Names.java").await?,
        [
            missing(2, "clone()"),
            missing(2, "toString()"),
            missing(4, "clone(int)"),
        ]
    );
    Ok(())
}
