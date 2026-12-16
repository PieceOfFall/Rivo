//! Spring's ReflectionTestUtils can use a bean property or the literal
//! method name. Name strings alone are insufficient usage evidence.
use super::{Result, findings, fs, workspace};

const BEAN: &str = r#"package tester;
class Bean {
    public void setName(String value) {}
    public void setName(int index) {}
    public String getName() { return "ok"; }
    private void setLegacy(Object value) {}
    private Object getLegacy() { return null; }
    public void setWrong(String value) {}
    public String getOther() { return ""; }
}
"#;

async fn methods(engine: &std::sync::Arc<super::Engine>, name: &str) -> Result<Vec<String>> {
    let rows = findings(engine, name, "warning").await?;
    Ok(rows
        .iter()
        .filter(|row| row["inspectionId"] == "unused")
        .filter_map(|row| row["description"].as_str())
        .filter(|s| s.contains("ethod '"))
        .map(str::to_owned)
        .collect())
}

#[tokio::test]
async fn spring_accessor_lookups_bind_the_owner_name_and_explicit_parameter_type() -> Result<()> {
    let client = r#"package tester;
import static org.springframework.test.util.ReflectionTestUtils.invokeSetterMethod;
import org.springframework.test.util.ReflectionTestUtils;
class Client {
    final Bean bean = new Bean();
    void run() {
        invokeSetterMethod(bean, "name", "test", String.class);
        ReflectionTestUtils.invokeGetterMethod(bean, "getName");
        invokeSetterMethod(bean, "setLegacy", "fixture");
        org.springframework.test.util.ReflectionTestUtils.invokeGetterMethod(bean, "legacy");
        invokeSetterMethod(new Elsewhere(), "wrong", "test");
    }
}
class Elsewhere { public void setWrong(String value) {} }
"#;
    let (root, e) = workspace(&[("Bean.java", BEAN), ("Client.java", client)])?;
    let rows = methods(&e, "Bean").await?;
    assert_eq!(
        rows,
        [
            "Method 'setName(int)' is never used",
            "Method 'setWrong(java.lang.String)' is never used",
            "Method 'getOther()' is never used"
        ],
        "{rows:?}"
    );
    fs::write(
        root.path().join("src/tester/Client.java"),
        client.replace("\"legacy\"", "\"other\""),
    )?;
    let refreshed = methods(&e, "Bean").await?;
    assert!(
        refreshed.iter().any(|s| s.contains("getLegacy()")),
        "{refreshed:?}"
    );
    assert!(
        !refreshed.iter().any(|s| s.contains("getOther()")),
        "{refreshed:?}"
    );
    Ok(())
}

#[tokio::test]
async fn user_helpers_and_unrelated_literals_do_not_hide_unused_getters() -> Result<()> {
    let client = r#"package tester;
class ReflectionTestUtils {
    static void invokeGetterMethod(Object target, String name) {}
}
class Client {
    void run(Bean bean) {
        ReflectionTestUtils.invokeGetterMethod(bean, "name");
        invokeGetterMethod(bean, "legacy");
        String note = "getOther";
    }
    void invokeGetterMethod(Object target, String name) {}
}
"#;
    let (_root, e) = workspace(&[("Bean.java", BEAN), ("Client.java", client)])?;
    let rows = methods(&e, "Bean").await?;
    for method in ["getLegacy()", "getName()", "getOther()"] {
        assert!(rows.iter().any(|s| s.contains(method)), "{rows:?}");
    }
    Ok(())
}
