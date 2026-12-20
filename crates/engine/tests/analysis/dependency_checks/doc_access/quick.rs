//! Quick documentation resolves links in a file scope. Diagnostic lookup
//! separately expands its candidates to report inaccessible declarations.
use super::{Result, fs, library, module, open};
use serde_json::json;

async fn compare(cases: &[(&str, &str, &str)]) -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    library(&jdk, &root.join("deps/store.jar"), "Exception")?;
    module(
        root,
        r#"<orderEntry type="inheritedJdk"/>
    <orderEntry type="module-library" scope="TEST">
      <library name="storage"><CLASSES><root url="jar://$PROJECT_DIR$/deps/store.jar!/"/></CLASSES></library>
    </orderEntry>"#,
    )?;
    fs::write(
        root.join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_1_8" project-jdk-name="sdk" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    fs::write(
        root.join("test/extra/Target.java"),
        "package extra; public class Target { public static void use() {} }",
    )?;
    let paths = [
        ("src/demo/Main.java", "demo"),
        ("test/spec/Main.java", "spec"),
    ];
    for (path, pkg) in paths {
        let mut src = format!("package {pkg};\npublic class Main {{\n");
        for (i, (comment, _, _)) in cases.iter().enumerate() {
            src.push_str(&format!(
                "    /** {comment} */\n    public void call{i}() {{}}\n"
            ));
        }
        src.push_str("    public int field;\n}\n");
        fs::write(root.join(path), src)?;
    }
    let engine = open(root)?;
    for (path, pkg) in [paths[0], paths[1], paths[0]] {
        for (i, (input, prod, test)) in cases.iter().enumerate() {
            let answer = engine
                .call(
                    "get_symbol_info",
                    json!({"filePath":path,"line":4+2*i,"column":17}),
                    Default::default(),
                )
                .await?;
            let doc = answer["documentation"].as_str().unwrap();
            let expected = if pkg == "demo" || test.is_empty() {
                prod
            } else {
                test
            };
            assert_eq!(
                doc.lines().last(),
                Some(expected.replace("$pkg", pkg).as_str()),
                "{path} {input}\n{doc}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn links_resolve_in_the_declaration_source_set_with_project_and_sdk_fallbacks() -> Result<()>
{
    compare(&[
        ("{@link ext.Storage#fetch(String)}","ext.Storage.fetch(String)","[`ext.Storage.fetch(String)`](psi_element://ext.Storage#fetch(java.lang.String))"),
        ("{@link ext.Storage}","ext.Storage","[`ext.Storage`](psi_element://ext.Storage)"),
        ("{@link ext.Storage.Sender#send()}","ext.Storage.Sender.send()","[`ext.Storage.Sender.send()`](psi_element://ext.Storage.Sender#send())"),
        ("{@link ext.Storage#fetch(long)}","ext.Storage.fetch(long)",""),
        ("{@linkplain ext.Storage#configure(String)}","ext.Storage.configure(String)","[ext.Storage.configure(String)](psi_element://ext.Storage#configure(java.lang.String))"),
        ("{@link extra.Target#use()}","[`extra.Target.use()`](psi_element://extra.Target#use())",""),
        ("{@link java.lang.String#isEmpty()}","[`String.isEmpty()`](psi_element://java.lang.String#isEmpty())",""),
        ("{@link ext}","[`ext`](psi_element://ext)",""),
        ("{@link extra}","[`extra`](psi_element://extra)",""),
        ("{@link java.lang}","[`java.lang`](psi_element://java.lang)",""),
    ]).await
}

#[tokio::test]
async fn html_links_require_a_visible_class_and_preserve_unresolved_fragments() -> Result<()> {
    compare(&[
        (
            r#"<a href="../extra/Target.html#use()">uses</a>"#,
            "[uses](../extra/Target.html#use())",
            "[uses](psi_element://extra.Target#use())",
        ),
        (
            r#"<a href="../ext/Storage.html#fetch(java.lang.String)">external</a>"#,
            "[external](../ext/Storage.html#fetch(java.lang.String))",
            "[external](psi_element://ext.Storage#fetch(java.lang.String))",
        ),
        (
            r#"<a href="../java/lang/String.html#isEmpty()">SDK</a>"#,
            "[SDK](psi_element://java.lang.String#isEmpty())",
            "",
        ),
        (
            r##"<a href="#call0()">Here</a>"##,
            "[Here](psi_element://$pkg.Main#call0())",
            "",
        ),
        (
            r##"<a href="#call0--">Here</a>"##,
            "[Here](psi_element://$pkg.Main#call0())",
            "",
        ),
        (
            r#"<a href="Main.html#missing">There</a>"#,
            "[There](psi_element://$pkg.Main###missing)",
            "",
        ),
        (
            r#"<a href="Main.html#call0()">There</a>"#,
            "[There](psi_element://$pkg.Main#call0())",
            "",
        ),
        (
            r#"<a href="Main.htm">Here</a>"#,
            "[Here](psi_element://$pkg.Main)",
            "",
        ),
        (
            r#"<a href="Main.HTML">Here</a>"#,
            "[Here](psi_element://$pkg.Main)",
            "",
        ),
        (
            "<a href='Main.html'>Single</a>",
            "[Single](psi_element://$pkg.Main)",
            "",
        ),
        (
            r#"<a href="package-summary.html">A</a> <a href='Main.html'>B</a>"#,
            "[A](psi_element://$pkg) [B](psi_element://$pkg.Main)",
            "",
        ),
        (
            r##"<a href="#field">field</a>"##,
            "[field](psi_element://$pkg.Main#field)",
            "",
        ),
        (r#"<a href="">empty</a>"#, "[empty]()", ""),
        (
            r##"<a href="#section">section</a>"##,
            "[section](psi_element://$pkg.Main###section)",
            "",
        ),
        (
            r#"<a href="../java/lang/String.html#substring-int-int-">sdk</a>"#,
            "[sdk](psi_element://java.lang.String#substring(int, int))",
            "",
        ),
        (
            r#"<a href="package-summary.html#fragment">package</a>"#,
            "[package](psi_element://$pkg###fragment)",
            "",
        ),
        (
            r#"<a href="./package-summary.html">here</a>"#,
            "[here](./package-summary.html)",
            "",
        ),
        (
            r#"<a href="../../demo/package-summary.html">here</a>"#,
            "[here](../../demo/package-summary.html)",
            "",
        ),
        (
            r#"<a href="bad/package-summary.html">here</a>"#,
            "[here](bad/package-summary.html)",
            "",
        ),
        (
            r#"<a href="https://example.org/path">here</a>"#,
            "[here](https://example.org/path)",
            "",
        ),
    ])
    .await
}

#[tokio::test]
async fn packages_are_shared_across_roots_but_type_access_keeps_the_file_scope() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("test/extra/Target.java"),
        "package extra; public class Target {}",
    )?;
    for (path, pkg) in [
        ("src/demo/Main.java", "demo"),
        ("test/spec/Main.java", "spec"),
    ] {
        fs::write(
            root.join(path),
            format!(
                r#"package {pkg};
/** {{@link extra}}
 * {{@link extr}}
 * {{@link extra.Missing}}
 * {{@link extra.Target}}
 */
public class Main {{}}"#
            ),
        )?;
    }
    let engine = open(root)?;
    for (path, production) in [("src/demo/Main.java", true), ("test/spec/Main.java", false)] {
        let mut expected = vec![
            super::missing(3, "extr"),
            super::missing(4, "extra.Missing"),
        ];
        if production {
            expected.push(super::inaccessible(5, "extra.Target"));
        }
        assert_eq!(super::errors(&engine, path).await?, expected);
    }
    Ok(())
}
