//! Assertion libraries may be available to an application only as Java 8 classfiles.
use super::{Command, Config, Engine, Result, ensure, fs, json};

#[tokio::test]
async fn binary_assertions_refine_the_subject_in_strict_and_enhanced_inspections() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let external = tempfile::tempdir()?;
    let project = tempfile::tempdir()?;
    let src = external.path();
    let root = project.path();
    fs::create_dir(src.join("classes"))?;
    fs::create_dir(root.join("libs"))?;
    fs::write(
        src.join("Assert.java"),
        r#"package org.springframework.util;
public final class Assert {
    public static void state(boolean ok, java.util.function.Supplier<String> msg) {
        if(!ok) throw new IllegalStateException(msg.get());
    }
    public static void notNull(Object value,String msg){
        if(value==null) throw new IllegalArgumentException(msg);
    }
}"#,
    )?;
    fs::write(
        src.join("Assertions.java"),
        r#"package org.assertj.core.api;
public final class Assertions {
    public static StringAssert assertThat(String s){ return new StringAssert(s); }
}"#,
    )?;
    fs::write(
        src.join("StringAssert.java"),
        r#"package org.assertj.core.api;
public final class StringAssert {
    private final String actual;
    public StringAssert(String s){actual=s;}
    public StringAssert as(String msg,Object... values){return this;}
    public StringAssert isNotNull(){if(actual==null)throw new AssertionError();return this;}
    public StringAssert isNull(){if(actual!=null)throw new AssertionError();return this;}
    public StringAssert isNotBlank(){if(actual==null || actual.trim().isEmpty())throw new AssertionError();return this;}
    public StringAssert hasSize(int size){if(actual==null || actual.length()!=size)throw new AssertionError();return this;}
}"#,
    )?;
    let compile = Command::new(jdk.join("bin/javac"))
        .current_dir(src)
        .args([
            "-proc:none",
            "-source",
            "8",
            "-target",
            "8",
            "-d",
            "classes",
            "Assert.java",
            "Assertions.java",
            "StringAssert.java",
        ])
        .output()?;
    ensure!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let jar = Command::new(jdk.join("bin/jar"))
        .current_dir(src.join("classes"))
        .arg("cf")
        .arg(root.join("libs/contracts.jar"))
        .arg(".")
        .output()?;
    ensure!(
        jar.status.success(),
        "{}",
        String::from_utf8_lossy(&jar.stderr)
    );
    let code = r#"import org.springframework.util.Assert;
import static org.assertj.core.api.Assertions.assertThat;
import org.jspecify.annotations.Nullable;
class Client {
    int a(@Nullable String s){ Assert.state(s!=null,()->"message");return s.length(); }
    int b(@Nullable String s){ Assert.notNull(s,"message");return s.length(); }
    int c(@Nullable String s){ assertThat(s).as("value").isNotNull();return s.length(); }
    int d(@Nullable String s){ assertThat(s).isNotBlank();return s.length(); }
    int e(@Nullable String s){ assertThat(s).hasSize(2);return s.length(); }
    int f(@Nullable String s){ assertThat(s).isNull();return s.length(); }
    int g(@Nullable String s){ assertThat("other").isNotNull();return s.length(); }
    int h(@Nullable String s){ assertThat(s).as(s=null).isNotNull();return s.length(); }
    int i(@Nullable String s){ assertThat(s).hasSize((s=null)==null?2:3);return s.length(); }
    int j(@Nullable String s){ Assert.notNull(s,s=null);return s.length(); }
    int k(@Nullable String s){ Assert.state(s==null,()->"message");return s.length(); }
}
"#;
    fs::write(root.join("Client.java"), code)?;
    for enhanced in [false, true] {
        let engine = Engine::new(
            &[root.to_owned()],
            Config {
                enhanced,
                ..Default::default()
            },
        )?;
        let out = engine
            .call(
                "lint_files",
                json!({"files":["Client.java"],"min_severity":"warning"}),
                Default::default(),
            )
            .await?;
        let rows = out["items"][0]["problems"].as_array().unwrap();
        assert!(
            !rows
                .iter()
                .any(|r| r["severity"] == "ERROR" || r["inspectionId"] == "IgnoreResultOfCall"),
            "{out}"
        );
        let flow: Vec<_> = rows
            .iter()
            .filter(|r| {
                r["inspectionId"] == "DataFlowIssue"
                    && r["description"]
                        .as_str()
                        .unwrap_or("")
                        .contains("invocation 'length'")
            })
            .map(|r| {
                (
                    r["line"].as_u64().unwrap(),
                    r["description"].as_str().unwrap().contains("will produce"),
                )
            })
            .collect();
        assert_eq!(
            flow,
            [
                (10, true),
                (11, false),
                (12, true),
                (13, true),
                (14, true),
                (15, true)
            ],
            "enhanced={enhanced}: {out}"
        );
    }
    Ok(())
}
