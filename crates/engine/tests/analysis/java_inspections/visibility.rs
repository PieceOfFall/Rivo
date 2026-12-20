//! Compare the module checker and ordinary visibility checker on the
//! same API surface. Collect complete diagnostic identities in visit order.
mod recorded;

use super::{Config, Engine, Result, fs, json};
use std::sync::Arc;

const RULE: &str = "ClassEscapesItsScope";
const DESCRIPTOR: &str = "module demo.library { exports api to java.base; opens internal; }";

fn configured(options: &str) -> Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for path in [
        ".idea/inspectionProfiles",
        "src/api",
        "src/internal",
        "test/api",
    ] {
        fs::create_dir_all(root.join(path))?;
    }
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><modules><module filepath="$PROJECT_DIR$/lib.iml"/></modules></project>"#,
    )?;
    fs::write(
        root.join("lib.iml"),
        r#"<module><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17">
        <content url="file://$MODULE_DIR$">
            <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/>
            <sourceFolder url="file://$MODULE_DIR$/test" isTestSource="true"/>
        </content></component></module>"#,
    )?;
    if !options.is_empty() {
        fs::write(
            root.join(".idea/inspectionProfiles/Project_Default.xml"),
            format!(
                r#"<component name="InspectionProjectProfileManager"><profile version="1.0"><option name="myName" value="Project Default"/>
            <inspection_tool class="{RULE}" enabled="true" level="ERROR" enabled_by_default="true">{options}</inspection_tool>
            </profile></component>"#
            ),
        )?;
    }
    Ok(dir)
}

fn project(
    source: &str,
    descriptor: Option<&str>,
    options: &str,
) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = configured(options)?;
    let root = dir.path();
    if let Some(module) = descriptor {
        fs::write(root.join("src/module-info.java"), module)?;
    }
    fs::write(root.join("src/api/Surface.java"), source)?;
    fs::write(
        root.join("src/internal/Detail.java"),
        "package internal; public class Detail { public static class Nested {} }",
    )?;
    fs::write(
        root.join("test/api/Tests.java"),
        "package api; public class Tests { public internal.Detail field; }",
    )?;
    let engine = Engine::new(&[root.to_owned()], Config::default())?;
    Ok((dir, engine))
}

type Finding = (u64, u64, String);

async fn inspect(engine: &Arc<Engine>, path: &str, severity: &str) -> Result<Vec<Finding>> {
    let response = engine
        .call(
            "lint_files",
            json!({"files":[path], "min_severity":severity.to_lowercase()}),
            Default::default(),
        )
        .await?;
    // A complete batch omits the optional pagination flag.
    assert!(response.get("more").is_none(), "{response}");
    let mut findings = vec![];
    for item in response["items"].as_array().unwrap() {
        assert!(item["notAnalyzedReason"].is_null(), "{item}");
        assert_ne!(item["timedOut"], true, "{item}");
        for p in item["problems"].as_array().unwrap() {
            assert_ne!(p["inspectionId"], "ClassEscapesDefinedScope", "{p}");
            if p["inspectionId"] == RULE {
                assert_eq!(p["severity"], severity);
                findings.push((
                    p["line"].as_u64().unwrap(),
                    p["column"].as_u64().unwrap(),
                    p["description"].as_str().unwrap().to_owned(),
                ));
            }
        }
    }
    Ok(findings)
}

async fn warnings(engine: &Arc<Engine>) -> Result<Vec<Finding>> {
    inspect(engine, "src/api/Surface.java", "WARNING").await
}

fn ordinary(line: u64, column: u64, reference: &str) -> Finding {
    (
        line,
        column,
        format!("Class '{reference}' is exposed outside its defined visibility scope"),
    )
}

fn unexported(line: u64, column: u64, reference: &str) -> Finding {
    (
        line,
        column,
        format!("Class '{reference}' is not exported from module 'demo.library'"),
    )
}

#[tokio::test]
async fn exported_api_checks_module_ownership_then_ordinary_visibility() -> Result<()> {
    let source = r#"package api;
import internal.*;
public class Surface {
    public Hidden field;
    public Detail viaImport;
    public internal.Detail.Nested qualified;
    protected static class Protected {}
    public Protected sameModule;
    public Host.Public nested;
    protected Hidden array(Hidden... items){return null;}
}
class Hidden {}
class Host { public static class Public {} }"#;
    let (_dir, engine) = project(source, Some(DESCRIPTOR), "")?;
    assert_eq!(
        warnings(&engine).await?,
        [
            unexported(4, 12, "Hidden"),
            unexported(5, 12, "Detail"),
            unexported(6, 12, "internal.Detail.Nested"),
            ordinary(8, 12, "Protected"),
            unexported(9, 12, "Host.Public"),
            unexported(10, 15, "Hidden"),
            unexported(10, 28, "Hidden"),
        ]
    );
    assert!(
        inspect(&engine, "test/api/Tests.java", "WARNING")
            .await?
            .is_empty()
    );
    for descriptor in [None, Some("module demo.library { opens api; }")] {
        let (_dir, engine) = project(source, descriptor, "")?;
        assert_eq!(
            warnings(&engine).await?,
            [
                ordinary(4, 12, "Hidden"),
                ordinary(8, 12, "Protected"),
                ordinary(10, 15, "Hidden"),
                ordinary(10, 28, "Hidden"),
            ]
        );
    }
    Ok(())
}

#[tokio::test]
async fn visit_bounds_throws_constants_and_parameterized_references_in_psi_order() -> Result<()> {
    let source = r#"package api;
import java.util.List;
public interface Surface extends Base<H> {
    H CONST=null;
    H method(H value) throws Failure;
    <T extends H> T bound(T value);
    <H> H identity(H value);
    class Public {}
    Public ok();
    class Container {
        private static class Box<T> {}
        public List<Box<H>> value;
        public Box<
            H> more;
        void body(){H local=null;}
    }
}
class H {}
interface Base<T> {}
class Failure extends Exception {}"#;
    let (_dir, engine) = project(source, None, "")?;
    assert_eq!(
        warnings(&engine).await?,
        [
            ordinary(4, 5, "H"),
            ordinary(5, 5, "H"),
            ordinary(5, 14, "H"),
            ordinary(5, 30, "Failure"),
            ordinary(6, 16, "H"),
            ordinary(12, 25, "H"),
            ordinary(12, 21, "Box<H>"),
            ordinary(14, 13, "H"),
            ordinary(13, 16, "Box< H>"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn lexical_containers_have_distinct_visibility_and_api_rules() -> Result<()> {
    let source = r#"package api;
public final class Surface {
    protected Hidden member;
    protected internal.Detail member2;
    protected static class Nested {}
    public Nested item;
    private static class PrivateOwner { public Hidden hidden; }
    void call(){class Local { public Hidden ignore; }}
}
class Hidden {
    private class Secret {}
    public Secret local;
    public class Inner {
        public Hidden outer;
        public Secret privateType;
    }
}"#;
    let (_dir, engine) = project(source, Some(DESCRIPTOR), "")?;
    assert_eq!(
        warnings(&engine).await?,
        [
            ordinary(3, 15, "Hidden"),
            unexported(6, 12, "Nested"),
            ordinary(12, 12, "Secret"),
            ordinary(14, 16, "Hidden"),
            ordinary(15, 16, "Secret"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn profile_short_name_and_suppression_id_select_different_controls() -> Result<()> {
    let source = r#"package api;
public class Surface {
    private static class Hidden {}
    Hidden local(Hidden arg){return arg;}
    public Hidden checked;
    @SuppressWarnings("ClassEscapesDefinedScope")
    public Hidden suppressed;
    @SuppressWarnings("ClassEscapesItsScope")
    public Hidden shortName;
    //noinspection ClassEscapesDefinedScope
    public Hidden commented;
    @SuppressWarnings("ClassEscapesDefinedScope")
    Hidden suppressedLocal;
}"#;
    let (_dir, engine) = project(source, Some(DESCRIPTOR), "")?;
    assert_eq!(
        warnings(&engine).await?,
        [
            unexported(5, 12, "Hidden"),
            unexported(9, 12, "Hidden"),
            unexported(11, 12, "Hidden"),
        ]
    );
    let profile = r#"<option name="checkModuleApi" value="false"/>
        <option name="checkPublicApi" value="false"/>
        <option name="checkPackageLocal" value="true"/>"#;
    let (_dir, engine) = project(source, Some(DESCRIPTOR), profile)?;
    assert_eq!(
        inspect(&engine, "src/api/Surface.java", "ERROR").await?,
        [ordinary(4, 5, "Hidden"), ordinary(4, 18, "Hidden"),]
    );
    Ok(())
}

#[tokio::test]
async fn annotation_methods_and_final_types_match_their_psi_modifiers() -> Result<()> {
    let source = r#"package api;
public @interface Surface {
    Choice type();
    Choice[] values();
    Class<? extends Hidden> target();
    Choice CONST=Choice.A;
    enum Options {
        OPEN;
        protected static class Inner {}
        public Inner nested;
        protected Hidden value;
    }
}
enum Choice { A }
class Hidden {}"#;
    let dir = configured("")?;
    fs::write(dir.path().join("src/module-info.java"), DESCRIPTOR)?;
    fs::write(dir.path().join("src/api/Surface.java"), source)?;
    // As with Headers.java and Records.java in the recorded set, both
    // declarations refer to the same package-private types.
    fs::write(
        dir.path().join("src/api/Item.java"),
        r#"package api;
public record Item(Choice key) {
    public Item(Choice key){this.key=key;}
    protected Hidden value(){return null;}
    public Choice key(){return key;}
}"#,
    )?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    assert_eq!(
        warnings(&engine).await?,
        [
            unexported(3, 5, "Choice"),
            unexported(4, 5, "Choice"),
            unexported(5, 21, "Hidden"),
            unexported(6, 5, "Choice"),
            unexported(10, 16, "Inner"),
            ordinary(11, 19, "Hidden"),
        ]
    );
    assert_eq!(
        inspect(&engine, "src/api/Item.java", "WARNING").await?,
        [
            unexported(3, 17, "Choice"),
            ordinary(4, 15, "Hidden"),
            unexported(5, 12, "Choice"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn suppression_values_are_resolved_in_their_declaration_context() -> Result<()> {
    let source = r#"package api;
public class Surface {
    private static final String KEY = "ClassEscapes" + "DefinedScope";
    @SuppressWarnings(value = {"unchecked", KEY})
    public Hidden byConstant;
    @SuppressWarnings("ClassEscapes" + "DefinedScope")
    public Hidden expression;
    /** @noinspection ClassEscapesDefinedScope */
    public Hidden documented;
    /** Example {@code @noinspection ClassEscapesDefinedScope} */
    public Hidden example;
    /** @noinspection unchecked
     * @noinspection ClassEscapesDefinedScope
     */
    public Hidden firstTagOnly;
    /** @noinspection ClassEscapesDefinedScope */
    public class Nested {
        public Hidden inside;
    }
    public Hidden sibling;
}
class Hidden {}"#;
    let (_root, engine) = project(source, None, "")?;
    assert_eq!(
        warnings(&engine).await?,
        [
            ordinary(7, 12, "Hidden"),
            ordinary(11, 12, "Hidden"),
            ordinary(15, 12, "Hidden"),
            ordinary(20, 12, "Hidden"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn string_ids_are_decoded_only_after_identifying_a_literal() -> Result<()> {
    let source = r#"package api;
public class Surface {
    @SuppressWarnings("\103lassEscapesDefinedScope")
    public Hidden octal;
    @SuppressWarnings("""
        ClassEscapes\
        DefinedScope
        """)
    public Hidden block;
    @SuppressWarnings("ClassEscapes" + "DefinedScope")
    public Hidden concatenation;
    @SuppressWarnings({"ClassEscapes", "DefinedScope"})
    public Hidden array;
    public Hidden plain;
}
class Hidden {}"#;
    let (_root, engine) = project(source, None, "")?;
    assert_eq!(
        warnings(&engine).await?,
        [
            ordinary(11, 12, "Hidden"),
            ordinary(13, 12, "Hidden"),
            ordinary(14, 12, "Hidden"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn annotation_declarations_can_own_member_records() -> Result<()> {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/visibility/annotation-member/Surface.java"
    ));
    let (_dir, engine) = project(source, Some(DESCRIPTOR), "")?;
    assert_eq!(
        warnings(&engine).await?,
        [
            unexported(3, 5, "Choice"),
            unexported(4, 5, "Choice"),
            unexported(5, 21, "Hidden"),
            unexported(6, 5, "Choice"),
            unexported(10, 16, "Inner"),
            ordinary(11, 19, "Hidden"),
            unexported(14, 21, "Choice"),
            ordinary(15, 19, "Hidden"),
            unexported(16, 16, "Choice"),
        ]
    );
    Ok(())
}
