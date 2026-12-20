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
