use super::spring::open;
use anyhow::Result;
use serde_json::json;
use std::fs;

const TOOL: &str = "trace_spring_config";

fn sample() -> Result<tempfile::TempDir> {
    let d = tempfile::tempdir()?;
    fs::write(
        d.path().join("Demo.java"),
        r#"package demo;
import org.springframework.boot.context.properties.ConfigurationProperties;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.boot.autoconfigure.condition.ConditionalOnProperty;
@ConfigurationProperties(prefix="demo")
class Options {
    private int maxRetries;
    private Network network;
    static class Network { String baseUrl; }
}
@ConditionalOnProperty(prefix="demo",name="enabled",havingValue="true")
class Client {
    @Value("${demo.network.base-url:https://secret-fallback}") private String endpoint;
    Client(@Value("${demo.max-retries:3}") int retry) {}
    @Value("${other.unset}") String missing;
}"#,
    )?;
    fs::write(
        d.path().join("application.yaml"),
        r#"demo:
  max-retries: 3
  network:
    base-url: "${DEMO_URL:https://hidden-value}"
  enabled: false
  hosts: [one, two]
  password: never-in-output
---
spring:
  config:
    activate:
      on-profile: prod
demo:
  max-retries: 9
"#,
    )?;
    fs::write(
        d.path().join("application-dev.properties"),
        r#"# comment
demo.maxRetries = 4
demo.network.baseUrl: ${DEV_URL:\
   secret-inline}
demo.unicode\u004bey=other-secret
"#,
    )?;
    Ok(d)
}

#[tokio::test]
async fn relaxed_keys_resolve_profiles_constructor_injection_and_nested_configuration_properties()
-> Result<()> {
    let d = sample()?;
    let e = open(d.path())?;
    let r = e
        .call(
            TOOL,
            json!({"key":"demo.max-retries","profile":"prod"}),
            Default::default(),
        )
        .await?;
    assert_eq!(r["total"], 1, "{r}");
    let key = &r["items"][0];
    let defs = key["definitions"].as_array().unwrap();
    assert_eq!(defs.len(), 3, "{r}");
    assert!(
        defs.iter()
            .any(|d| d["profile"] == "prod" && d["active"] == true && d["line"] == 14)
    );
    assert!(
        defs.iter()
            .any(|d| d["profile"] == "dev" && d["active"] == false && d["line"] == 2)
    );
    let refs = key["references"].as_array().unwrap();
    assert!(
        refs.iter()
            .any(|b| b["kind"] == "Value" && b["parameter"] == "retry" && b["hasDefault"] == true),
        "{r}"
    );
    assert!(
        refs.iter()
            .any(|b| b["symbol"] == "demo.Options.maxRetries")
    );
    let r = e
        .call(
            TOOL,
            json!({"key":"demo.network.baseUrl"}),
            Default::default(),
        )
        .await?;
    let url = &r["items"][0];
    assert_eq!(url["definitions"].as_array().unwrap().len(), 2, "{r}");
    let refs = url["references"].as_array().unwrap();
    assert!(
        refs.iter()
            .any(|b| b["symbol"] == "demo.Options.Network.baseUrl")
    );
    assert!(refs.iter().any(|b| b["symbol"] == "demo.Client.endpoint"));
    Ok(())
}

#[tokio::test]
async fn sources_and_placeholders_never_echo_values_or_read_environment_variables() -> Result<()> {
    let d = sample()?;
    let e = open(d.path())?;
    let r = e.call(TOOL, json!({}), Default::default()).await?;
    for text in [
        "never-in-output",
        "hidden-value",
        "secret-fallback",
        "secret-inline",
        "other-secret",
    ] {
        assert!(!r.to_string().contains(text), "{r}");
    }
    let rows = r["items"].as_array().unwrap();
    let get = |name: &str| {
        rows.iter()
            .find(|v| v["key"] == name)
            .unwrap_or_else(|| panic!("missing {name} in {r}"))
    };
    assert_eq!(get("DEMO_URL")["references"][0]["kind"], "Placeholder");
    assert_eq!(get("DEV_URL")["references"][0]["hasDefault"], true);
    assert_eq!(get("demo.hosts[1]")["definitions"][0]["line"], 6);
    assert_eq!(get("demo.unicodeKey")["definitions"][0]["line"], 5);
    assert_eq!(
        get("demo.enabled")["references"][0]["kind"],
        "ConditionalOnProperty"
    );
    assert_eq!(get("other.unset")["status"], "unresolved");
    Ok(())
}

#[tokio::test]
async fn filters_pages_malformed_files_and_live_resource_changes_are_visible() -> Result<()> {
    let d = sample()?;
    let e = open(d.path())?;
    let r = e
        .call(
            TOOL,
            json!({"prefix":"demo.network","limit":1}),
            Default::default(),
        )
        .await?;
    assert_eq!(r["total"], 1, "{r}");
    fs::write(
        d.path().join("application-extra.yml"),
        "demo:\n  network:\n    path: a\n",
    )?;
    fs::write(
        d.path().join("application-bad.yml"),
        "invalid: [dont-print-value\n",
    )?;
    let r = e
        .call(
            TOOL,
            json!({"prefix":"demo.network","limit":1}),
            Default::default(),
        )
        .await?;
    assert_eq!(r["total"], 2, "{r}");
    assert_eq!(r["nextOffset"], 1);
    assert!(
        r["warnings"][0]
            .as_str()
            .unwrap()
            .contains("application-bad.yml")
    );
    assert!(!r.to_string().contains("dont-print-value"));
    let r = e
        .call(
            TOOL,
            json!({"symbolFqn":"demo.Client.endpoint"}),
            Default::default(),
        )
        .await?;
    assert_eq!(r["total"], 1);
    for q in [
        json!({"key":""}),
        json!({"limit":0}),
        json!({"prefix":" "}),
        json!({"symbolFqn":"nobody"}),
    ] {
        assert!(e.call(TOOL, q, Default::default()).await.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn a_java8_instance_setter_can_bind_a_static_backing_field_and_kotlin_placeholders()
-> Result<()> {
    let dir = sample()?;
    fs::write(
        dir.path().join("Storage.java"),
        r#"package demo;
import org.springframework.boot.context.properties.ConfigurationProperties;
@ConfigurationProperties("storage") class Storage {
    private static String path;
    public void setPath(String newPath){Storage.path=newPath;}
    public static void setDebug(boolean value){}
    private void setHidden(String value){}
}
"#,
    )?;
    fs::write(
        dir.path().join("ClientKt.kt"),
        r#"package demo
import org.springframework.beans.factory.annotation.Value
class ClientKt(@Value("\${storage.path:hidden-file}") private val folder: String)
"#,
    )?;
    fs::write(
        dir.path().join("application-prod.properties"),
        "storage.path=private-path\n",
    )?;
    let e = open(dir.path())?;
    let r = e
        .call(
            TOOL,
            json!({"prefix":"storage","profile":"dev"}),
            Default::default(),
        )
        .await?;
    assert_eq!(r["total"], 1, "{r}");
    let key = &r["items"][0];
    assert_eq!(key["status"], "inactive");
    let refs = key["references"].as_array().unwrap();
    assert!(
        refs.iter()
            .any(|v| v["symbol"] == "demo.Storage.setPath(String)"
                && v["kind"] == "ConfigurationProperties"),
        "{r}"
    );
    assert!(
        refs.iter().any(
            |v| v["symbol"].as_str().unwrap().starts_with("demo.ClientKt")
                && v["hasDefault"] == true
        ),
        "{r}"
    );
    assert_eq!(refs.len(), 2, "{r}");
    assert!(!r.to_string().contains("hidden-file"));
    Ok(())
}

#[tokio::test]
async fn imports_stay_on_the_local_classpath_and_never_scan_unselected_yaml_files() -> Result<()> {
    let dir = sample()?;
    let root = dir.path();
    let resources = root.join("generator/src/main/resources");
    fs::create_dir_all(resources.join("extra"))?;
    fs::write(
        root.join("Gen.java"),
        r#"package demo;
import org.springframework.context.annotation.PropertySource;
import org.springframework.boot.context.properties.ConfigurationProperties;
@PropertySource(value={"classpath:generator.yml","file:/unrelated.properties"})
@ConfigurationProperties("gen") class Gen { public String author; }
"#,
    )?;
    fs::write(
        resources.join("generator.yml"),
        "gen:\n  author: hidden-author\n",
    )?;
    fs::write(
        resources.join("application.properties"),
        "spring.config.import=optional:classpath:extra/custom.properties,https://invalid.example/something\n",
    )?;
    fs::write(
        resources.join("extra/custom.properties"),
        "gen.retries=42\nspring.config.import=classpath:extra/custom.properties\n",
    )?;
    fs::write(
        resources.join("unrelated.properties"),
        "gen.doNotRead=hidden-ignored\n",
    )?;
    fs::write(root.join("arbitrary.yml"), "gen:\n  leak: unrelated\n")?;
    let e = open(root)?;
    let report = e
        .call(TOOL, json!({"prefix":"gen"}), Default::default())
        .await?;
    assert_eq!(report["total"], 2, "{report}");
    let author = &report["items"][0];
    assert_eq!(
        author["definitions"][0]["filePath"],
        "generator/src/main/resources/generator.yml"
    );
    assert_eq!(author["definitions"][0]["source"], "PropertySource");
    assert_eq!(author["references"][0]["symbol"], "demo.Gen.author");
    assert_eq!(
        report["items"][1]["definitions"][0]["source"],
        "ConfigImport"
    );
    assert!(!report.to_string().contains("hidden-author"));
    Ok(())
}
