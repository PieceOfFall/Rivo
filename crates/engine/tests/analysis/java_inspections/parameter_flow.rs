//! Java 8 annotation contracts on the entry and exit paths of a method.
use super::{findings, workspace};
use anyhow::{Result, ensure};
use serde_json::Value;

macro_rules! stub {
    ($path:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/inspections/parameters/",
            $path
        ))
    };
}

async fn inspect(imports: &str, method: &str, declarations: &str) -> Result<Vec<Value>> {
    inspect_mode(imports, method, declarations, false).await
}

async fn inspect_mode(
    imports: &str,
    method: &str,
    declarations: &str,
    enhanced: bool,
) -> Result<Vec<Value>> {
    let code = format!(
        "package tester; import org.jspecify.annotations.Nullable; import org.jspecify.annotations.NonNull; {imports}\npublic class Use {{ public static {method}\n{declarations} }}"
    );
    let (root, engine) = workspace(&[
        ("Use.java", &code),
        ("Assert.java", stub!("org/springframework/util/Assert.java")),
        ("Fluent.java", stub!("org/assertj/core/api/Assertions.java")),
        (
            "ObjectAssert.java",
            stub!("org/assertj/core/api/ObjectAssert.java"),
        ),
        ("Junit.java", stub!("org/junit/jupiter/api/Assertions.java")),
    ])?;
    let engine = if enhanced {
        rivo_engine::Engine::new(
            &[root.path().into()],
            rivo_engine::Config {
                enhanced: true,
                ..Default::default()
            },
        )?
    } else {
        engine
    };
    let mut rows = findings(&engine, "Use", "warning").await?;
    ensure!(
        !rows.iter().any(|r| r["severity"] == "ERROR"),
        "{method}: {rows:?}"
    );
    rows.retain(|r| {
        matches!(
            r["inspectionId"].as_str(),
            Some("DataFlowIssue" | "ConstantValue")
        )
    });
    Ok(rows)
}

async fn check(method: &str, message: &str) -> Result<()> {
    let rows = inspect("", method, "").await?;
    let ok = if message.is_empty() {
        rows.is_empty()
    } else {
        rows.len() == 1 && rows[0]["description"].as_str().unwrap().contains(message)
    };
    ensure!(ok, "{method}: {rows:?}");
    Ok(())
}

#[tokio::test]
async fn java8_nullable_inputs_follow_their_own_scopes_and_type_paths() -> Result<()> {
    for method in [
        "int run(@Nullable String value){ return value.length(); }",
        "int run(@org.jetbrains.annotations.Nullable String value){ return value.length(); }",
        "int run(@Nullable String value){ String copy=value; return copy.length(); }",
        "int run(@Nullable String value){ if(System.nanoTime()>0) value=\"ok\"; return value.length(); }",
        "int run(@Nullable String value){ java.util.function.IntSupplier f=()->value.length(); return f.getAsInt(); }",
    ] {
        check(method, "Method invocation 'length' may").await?;
    }
    check(
        "int run(String @Nullable [] value){return value.length;}",
        "Dereference of 'value' may",
    )
    .await?;
    check(
        "int run(@Nullable Integer n){return n;}",
        "Unboxing of 'n' may",
    )
    .await?;
    for method in [
        "int run(String value){ return value.length(); }",
        "int run(@Nullable String value){ if(value==null)return 0; return value.length(); }",
        "int run(@Nullable String value){ value=\"ok\"; return value.length(); }",
        "int run(@Nullable String value){ String t=value; if(t==null) return 0; return value.length(); }",
        "int run(@Nullable String[] value){ return value.length; }",
        "int run(@Nullable String... value){ return value.length; }",
        "int run(String [] @Nullable [] value){ return value.length; }",
        "int run(@Nullable Integer n){return n==null?0:n;}",
        "int run(@other.Nullable String value){return value.length();}",
    ] {
        check(method, "").await?;
    }
    Ok(())
}

#[tokio::test]
async fn java8_parameter_types_include_postfix_dimensions_and_indexed_components() -> Result<()> {
    check(
        "int run(@Nullable String[] items){return items[0].length();}",
        "Method invocation 'length' may",
    )
    .await?;
    check(
        "int run(String items @Nullable []){return items.length;}",
        "Dereference of 'items' may",
    )
    .await?;
    check(
        "int run(@NonNull String s){return s==null?1:0;}",
        "Condition 's==null' is always 'false'",
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn non_null_results_respect_guards_and_nested_lambda_return_types() -> Result<()> {
    check(
        "@NonNull String run(@Nullable String s){return s;}",
        "Expression 's' might evaluate to null but is returned by the method declared as @NonNull",
    )
    .await?;
    check(
        "@NonNull String run(){return null;}",
        "'null' is returned by the method declared as @NonNull",
    )
    .await?;
    check(
        "@org.jetbrains.annotations.NotNull String run(){return null;}",
        "'null' is returned by the method declared as @NotNull",
    )
    .await?;
    for method in [
        "@NonNull String run(@Nullable String s){return s==null?\"\":s;}",
        "@NonNull String run(@Nullable String s){if(s==null)throw new IllegalArgumentException(); return s;}",
        "@NonNull String run(){java.util.function.Supplier<String> f=()->{return null;}; return \"ok\";}",
        "@NonNull String[] run(){return null;}",
        "@Nullable String run(){return null;}",
    ] {
        check(method, "").await?;
    }
    Ok(())
}

#[tokio::test]
async fn spring_overloaded_failure_contracts_bind_supplier_lambdas() -> Result<()> {
    let import = "import org.springframework.util.Assert;";
    for call in [
        "Assert.state(s!=null,\"missing\")",
        "Assert.state(s!=null, ()->\"missing\")",
        "Assert.state(s!=null && !s.isEmpty(), ()->\"missing\"+s)",
        "Assert.notNull(s, ()->\"missing\")",
    ] {
        let method = format!("int run(@Nullable String s){{{call}; return s.length();}}");
        let rows = inspect(import, &method, "").await?;
        ensure!(rows.is_empty(), "{call}: {rows:?}");
    }
    let rows=inspect(import,"int run(@Nullable String s){ Assert.state(s==null, ()->\"unexpected\"); return s.length();}","").await?;
    ensure!(
        rows.len() == 1
            && rows[0]["description"]
                .as_str()
                .unwrap()
                .contains("will produce"),
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn junit_assertions_refine_only_the_matching_framework_and_value() -> Result<()> {
    for call in [
        "assertNotNull(s)",
        "assertTrue(s!=null)",
        "assertFalse(s==null)",
        "assertTrue(s!=null && !s.isEmpty())",
    ] {
        let name = call.split('(').next().unwrap();
        let import = format!("import static org.junit.jupiter.api.Assertions.{name};");
        let method = format!("int run(@Nullable String s){{{call}; return s.length();}}");
        let rows = inspect(&import, &method, "").await?;
        ensure!(rows.is_empty(), "{call}: {rows:?}");
    }
    let method = "int run(@Nullable String s){org.junit.jupiter.api.Assertions.assertNull(s); return s.length();}";
    let rows = inspect("", method, "").await?;
    ensure!(
        rows.len() == 1
            && rows[0]["description"]
                .as_str()
                .unwrap()
                .contains("will produce"),
        "{rows:?}"
    );
    for (imports, decl) in [
        ("", "static void assertNotNull(Object x){}"),
        (
            "import static org.junit.jupiter.api.Assertions.assertNotNull;",
            "static void assertNotNull(String x){}",
        ),
        ("import static other.Assertions.assertNotNull;", ""),
    ] {
        let rows = inspect(
            imports,
            "int run(@Nullable String s){assertNotNull(s);return s.length();}",
            decl,
        )
        .await?;
        ensure!(
            rows.len() == 1
                && rows[0]["description"]
                    .as_str()
                    .unwrap()
                    .contains("may produce"),
            "{imports}: {rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn enhanced_assertj_matches_a_stable_chain_but_ignores_custom_lookalikes() -> Result<()> {
    let import = "import static org.assertj.core.api.Assertions.assertThat;";
    for chain in [
        "assertThat(s).isNotNull()",
        "assertThat(s).as(\"label\").isNotNull()",
        "assertThat(s).describedAs(\"value %s\",s).isNotNull()",
    ] {
        let method = format!("int run(@Nullable String s){{{chain}; return s.length();}}");
        let strict = inspect(import, &method, "").await?;
        ensure!(strict.len() == 1, "{chain}: {strict:?}");
        let rows = inspect_mode(import, &method, "", true).await?;
        ensure!(rows.is_empty(), "{chain}: {rows:?}");
    }
    for (statement, decl) in [
        ("assertThat(\"other\").isNotNull();", ""),
        ("assertThat(s).as(s=\"changed\").isNotNull(); s=null;", ""),
        ("assertThat(s).as(s=null).isNotNull();", ""),
        (
            "assertThat(s).isNotNull();",
            "static org.assertj.core.api.ObjectAssert<String> assertThat(String s){return null;}",
        ),
        ("assertThat(s).isEqualTo(System.getenv(\"key\"));", ""),
        ("if(System.nanoTime()>0) assertThat(s).isNotNull();", ""),
    ] {
        let method = format!("int run(@Nullable String s){{{statement} return s.length();}}");
        let rows = inspect_mode(import, &method, decl, true).await?;
        ensure!(
            rows.iter().any(|x| x["description"]
                .as_str()
                .is_some_and(|s| s.contains("invocation 'length'"))),
            "{statement}: {rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn positive_instanceof_is_a_reference_guard_only_when_asserted_true() -> Result<()> {
    let imports = "import org.springframework.util.Assert;";
    for guard in [
        "Assert.state(value instanceof String, \"need text\")",
        "Assert.state(value instanceof String && !((String)value).isEmpty(), ()->\"need text\")",
    ] {
        let method =
            format!("int run(@Nullable Object value){{{guard};return ((String)value).length();}}");
        let rows = inspect(imports, &method, "").await?;
        ensure!(rows.is_empty(), "{method}: {rows:?}");
    }
    let method = "int run(@Nullable Object value){Assert.state(!(value instanceof Integer),\"no integer\");return value.hashCode();}";
    let rows = inspect(imports, method, "").await?;
    ensure!(
        rows.len() == 1
            && rows[0]["description"]
                .as_str()
                .unwrap()
                .contains("may produce"),
        "{rows:?}"
    );
    Ok(())
}

pub(super) async fn inspect_for_array(body: &str) -> Result<Vec<String>> {
    let method =
        format!("int run(@Nullable String[] a,@Nullable String[] other,int i,int j){{{body}}}");
    let rows = inspect("", &method, "").await?;
    Ok(rows
        .into_iter()
        .filter(|r| r["inspectionId"] == "DataFlowIssue")
        .map(|r| r["description"].as_str().unwrap().to_owned())
        .collect())
}

#[tokio::test]
async fn junit_null_comparisons_suggest_an_assertion_only_for_the_bound_method() -> Result<()> {
    let source = r#"package tester;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.assertFalse;
class Example {
    void a(String x) {assertTrue(x!=null);}
    void b(String x) {assertTrue(null==x);}
    void c(String x) {assertFalse(x==null);}
    void d(String x) {assertFalse(null!=x);}
    void e(String x) {assertTrue(x!=null && !x.isEmpty());}
    void f(String x) {Other.assertTrue(x!=null);}
    void g(String x) {
        //noinspection SimplifiableAssertion
        assertTrue(x!=null);
    }
}
class Other {static void assertTrue(boolean value){}}
"#;
    let (_root, engine) = workspace(&[
        ("Example.java", source),
        ("Junit.java", stub!("org/junit/jupiter/api/Assertions.java")),
    ])?;
    let items = findings(&engine, "Example", "strong_warning").await?;
    let mut selected = items
        .iter()
        .filter(|row| row["inspectionId"] == "SimplifiableAssertion");
    for (line, assertion, desired) in [
        (5, "assertTrue", "assertNotNull"),
        (6, "assertTrue", "assertNull"),
        (7, "assertFalse", "assertNotNull"),
        (8, "assertFalse", "assertNull"),
    ] {
        let Some(row) = selected.next() else {
            anyhow::bail!("{line}: {items:?}")
        };
        assert_eq!(row["line"], line);
        assert_eq!(row["column"], 23);
        assert_eq!(row["severity"], "WARNING");
        assert_eq!(
            row["description"],
            format!("'{assertion}()' can be simplified to '{desired}()'")
        );
    }
    assert!(selected.next().is_none(), "{items:?}");
    Ok(())
}
