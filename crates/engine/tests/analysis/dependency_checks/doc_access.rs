//! Resolve documentation with expanded candidates but report accessibility
//! from the declaration's normal source set. Code keeps its compile scope.
use super::{Result, errors, fs, library, open};
use std::path::Path;

fn module(root: &Path, libraries: &str) -> Result<()> {
    for path in [".idea", "src/demo", "src/model", "test/spec", "test/extra"] {
        fs::create_dir_all(root.join(path))?;
    }
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><modules><module filepath="$PROJECT_DIR$/app.iml"/></modules></project>"#,
    )?;
    fs::write(
        root.join("app.iml"),
        format!(
            r#"<module><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_1_8">
            <content url="file://$MODULE_DIR$">
              <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/>
              <sourceFolder url="file://$MODULE_DIR$/test" isTestSource="true"/>
            </content>{libraries}</component></module>"#
        ),
    )?;
    Ok(())
}

fn inaccessible(line: u64, target: &str) -> (u64, String) {
    (line, format!("Symbol '{target}' is inaccessible from here"))
}

fn missing(line: u64, target: &str) -> (u64, String) {
    (line, format!("Cannot resolve symbol '{target}'"))
}

mod hierarchy;
mod quick;
mod signatures;
mod values;

#[tokio::test]
async fn javadoc_looks_up_test_dependency_members_before_checking_visibility() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    library(&jdk, &root.join("deps/store.jar"), "Exception")?;
    module(
        root,
        r#"<orderEntry type="module-library" scope="TEST">
        <library name="storage"><CLASSES><root url="jar://$PROJECT_DIR$/deps/store.jar!/"/></CLASSES></library>
    </orderEntry>"#,
    )?;
    let doc = r#"package demo;
/** {@link ext.Storage#fetch(String)}
 * {@linkplain ext.Storage#fetch(long)}
 * @see ext.Storage#configure(String)
 */
public class Main {}"#;
    fs::write(root.join("src/demo/Main.java"), doc)?;
    fs::write(
        root.join("test/spec/Example.java"),
        doc.replace("package demo", "package spec")
            .replace("Main", "Example"),
    )?;
    let engine = open(root)?;
    for file in [
        "test/spec/Example.java",
        "src/demo/Main.java",
        "test/spec/Example.java",
    ] {
        let rows = errors(&engine, file).await?;
        if file.starts_with("src/") {
            assert_eq!(
                rows,
                [
                    inaccessible(2, "fetch(String)"),
                    inaccessible(2, "ext.Storage"),
                    missing(3, "fetch(long)"),
                    inaccessible(3, "ext.Storage"),
                    inaccessible(4, "configure(String)"),
                    inaccessible(4, "ext.Storage"),
                ]
            );
        } else {
            assert_eq!(
                rows,
                [
                    missing(3, "fetch(long)"),
                    inaccessible(4, "configure(String)")
                ]
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn javadoc_separates_test_source_and_missing_classes_from_missing_members() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("test/extra/Target.java"),
        "package extra; public class Target { public static int number; }",
    )?;
    fs::write(
        root.join("src/demo/Main.java"),
        r#"package demo;
/** {@link extra.Target#number}
 * {@link extra.Target#missing}
 * @see extra.Missing#number
 */
public class Main {}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Main.java").await?,
        [
            inaccessible(2, "number"),
            inaccessible(2, "extra.Target"),
            missing(3, "missing"),
            inaccessible(3, "extra.Target"),
            missing(4, "number"),
            missing(4, "extra.Missing"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn javadoc_checks_all_matching_overloads_and_the_lexical_owner() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/model/Api.java"),
        r#"package model;
public class Api {
    public static int mix(int n){return n;}
    private static int mix(String n){return 0;}
    protected static int shared;
    static int internal;
    private int id;
    static class Closed {}
    public static class Open {}
}"#,
    )?;
    fs::write(
        root.join("src/demo/Client.java"),
        r#"package demo;
/** {@link model.Api#mix(int)}
 * {@link model.Api#mix(String)}
 * {@link model.Api#mix}
 * {@link model.Api#mix(char)}
 * {@link model.Api#shared}
 * {@link model.Api#internal}
 * {@link model.Api.Open}
 * {@link model.Api.Closed}
 * {@link #id}
 * {@link #own}
 * {@link #missing()}
 * @see #own
 */
class Client extends model.Api {
    private int own;
}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Client.java").await?,
        [
            inaccessible(3, "mix(String)"),
            inaccessible(4, "mix"),
            missing(5, "mix(char)"),
            inaccessible(7, "internal"),
            inaccessible(9, "model.Api.Closed"),
            inaccessible(10, "id"),
            missing(12, "missing()"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn reference_diagnostics_visit_children_before_their_owning_declaration() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Example.java"),
        r#"package demo;
/** {@link TopMissing} */
class Example {
    /** {@link MissingField} */
    int n;
    /** {@link MissingMethod} */
    void run(){}
    /** {@link MissingNested} */
    class Nested {
        /** {@link MissingChild} */
        void call(){}
    }
}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Example.java").await?,
        [
            missing(4, "MissingField"),
            missing(6, "MissingMethod"),
            missing(10, "MissingChild"),
            missing(8, "MissingNested"),
            missing(2, "TopMissing")
        ]
    );
    Ok(())
}

#[tokio::test]
async fn compile_scope_includes_production_in_the_requesting_module() -> Result<()> {
    for build in ["pom.xml", "build.gradle", "plain"] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        match build {
            "pom.xml" => fs::write(
                root.join(build),
                r#"<project><modelVersion>4.0.0</modelVersion>
            <groupId>local</groupId><artifactId>app</artifactId><version>1</version></project>"#,
            )?,
            "build.gradle" => fs::write(root.join(build), "plugins { id 'java' }")?,
            _ => (),
        }
        let main = "src/main/java/demo";
        let test = "src/test/java/demo";
        fs::create_dir_all(root.join(main))?;
        fs::create_dir_all(root.join(test))?;
        fs::write(
            root.join(main).join("Api.java"),
            r#"package demo;
public class Api {
    public static int read(int n){return n;}
    private int hidden;
}"#,
        )?;
        fs::write(
            root.join(main).join("Use.java"),
            r#"package demo;
/** {@link Api} {@link Api#read(int)} {@link Api#hidden} {@link TestOnly}
 * {@link Use} {@link #process()} {@link Local} {@link #absent()}
 */
public class Use {
    /** @throws Problem when bad */
    public void process(){}
}
class Local {}
class Problem extends RuntimeException {}"#,
        )?;
        fs::write(
            root.join(test).join("TestOnly.java"),
            r#"package demo;
/** {@link Api} {@link Api#read(int)} {@link Api#hidden} {@link TestOnly}
 * {@link Use} {@link Use#process()} {@link Local} {@link #absent()}
 */
public class TestOnly {}"#,
        )?;
        let engine = open(root)?;
        assert_eq!(
            errors(&engine, &format!("{main}/Use.java")).await?,
            [
                inaccessible(2, "hidden"),
                inaccessible(2, "TestOnly"),
                missing(3, "absent()")
            ],
            "{build}"
        );
        assert_eq!(
            errors(&engine, &format!("{test}/TestOnly.java")).await?,
            [inaccessible(2, "hidden"), missing(3, "absent()")],
            "{build}"
        );
    }
    Ok(())
}
