//! Only the read-only, enhanced public interface sees Boot registrations.
use super::spring::open;
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path};

const TOOL: &str = "trace_spring_autoconfiguration";
const IMPORTS: &str =
    "META-INF/spring/org.springframework.boot.autoconfigure.AutoConfiguration.imports";
const REPLACEMENTS: &str =
    "META-INF/spring/org.springframework.boot.autoconfigure.AutoConfiguration.replacements";
const FACTORIES: &str = "META-INF/spring.factories";
const ENABLE: &str = "org.springframework.boot.autoconfigure.EnableAutoConfiguration";

fn put(root: &Path, name: &str, body: &str) -> Result<()> {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, body)?;
    Ok(())
}

fn row<'a>(data: &'a Value, name: &str) -> &'a Value {
    data["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["className"] == name)
        .unwrap_or_else(|| panic!("{name} missing from {data}"))
}

#[tokio::test]
async fn boot_2_and_modern_candidates_share_origins_but_exclusions_are_scoped() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path();
    let resources = root.join("src/main/resources");
    put(
        root,
        "pom.xml",
        "<project><properties><java.version>1.8</java.version></properties></project>",
    )?;
    put(
        &resources,
        FACTORIES,
        &format!("other.key=demo.Noise\n{ENABLE}=\\\n demo.Legacy,\\\n demo.Shared\n"),
    )?;
    put(
        &resources,
        IMPORTS,
        "# Modern Boot\n demo.Shared # optional comment\n demo.Current\n",
    )?;
    put(&resources, REPLACEMENTS, "demo.Previous=demo.Current\n")?;
    put(
        root,
        "src/main/java/demo/App.java",
        r#"package demo;
import org.springframework.boot.autoconfigure.*;
@SpringBootApplication(exclude=Legacy.class, excludeName={"demo.Previous"})
@ImportAutoConfiguration(classes=Extra.class)
class App {}
@SpringBootApplication class Other {}
class Extra {}
class Legacy {}
class Shared {}
class Current {}"#,
    )?;
    let e = open(root)?;
    let result = e
        .call(
            TOOL,
            json!({"application":"demo.App","includeLibraries":false}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["total"], 4, "{result}");
    assert!(!result.to_string().contains("demo.Noise"));
    assert_eq!(
        row(&result, "demo.Legacy")["decision"],
        "excluded",
        "{result}"
    );
    assert_eq!(row(&result, "demo.Legacy")["origins"][0]["line"], 2);
    assert_eq!(row(&result, "demo.Current")["decision"], "excluded");
    assert_eq!(
        row(&result, "demo.Current")["exclusions"][0]["replacedName"],
        "demo.Previous"
    );
    let common = row(&result, "demo.Shared");
    assert_eq!(common["origins"].as_array().unwrap().len(), 2);
    assert!(
        common["origins"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["kind"] == "AutoConfiguration.imports" && v["line"] == 2)
    );
    assert_eq!(
        common["declaration"]["filePath"],
        "src/main/java/demo/App.java"
    );
    assert_eq!(
        row(&result, "demo.Extra")["origins"][0]["kind"],
        "ImportAutoConfiguration"
    );
    let other = e
        .call(
            TOOL,
            json!({"application":"demo.Other","includeLibraries":false}),
            Default::default(),
        )
        .await?;
    assert_eq!(other["total"], 3);
    assert_eq!(row(&other, "demo.Legacy")["decision"], "candidate");
    assert_eq!(row(&other, "demo.Current")["decision"], "candidate");
    assert!(
        e.call(
            TOOL,
            json!({"application":"demo.Invalid"}),
            Default::default()
        )
        .await
        .is_err()
    );
    Ok(())
}

const METADATA: &str = "META-INF/spring-autoconfigure-metadata.properties";

#[tokio::test]
async fn discovered_dependencies_supply_order_and_class_conditions_without_running_wrappers()
-> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let d = tempfile::tempdir()?;
    let root = d.path().join("app");
    fs::create_dir_all(root.join("lib"))?;
    put(&root, "mvnw", "#!/bin/sh\ntouch executed\n")?;
    put(
        &root,
        "pom.xml",
        "<project><artifactId>demo</artifactId></project>",
    )?;
    let lib = d.path().join("metadata");
    put(&lib, IMPORTS, "lib.Match\nlib.Need\nlib.Other\n")?;
    put(
        &lib,
        METADATA,
        concat!(
            "lib.Match.ConditionalOnClass=java.lang.String\n",
            "lib.Match.AutoConfigureAfter=lib.Other\n",
            "lib.Match.AutoConfigureBefore=lib.Need\n",
            "lib.Match.AutoConfigureOrder=15\n",
            "lib.Need.ConditionalOnClass=missing.Driver\n",
            "lib.Hidden.ConditionalOnClass=java.lang.String\n"
        ),
    )?;
    assert!(
        std::process::Command::new(jdk.join("bin/jar"))
            .current_dir(&lib)
            .arg("cf")
            .arg(root.join("lib/starter.jar"))
            .arg("META-INF")
            .status()?
            .success()
    );
    let e = open(&root)?;
    let result = e
        .call(
            TOOL,
            json!({"requiresClass":"java.lang.String"}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["total"], 1, "{result}");
    let matched = row(&result, "lib.Match");
    assert_eq!(matched["conditions"][0]["status"], "matched");
    assert_eq!(matched["before"], json!(["lib.Need"]));
    assert_eq!(matched["after"], json!(["lib.Other"]));
    assert_eq!(matched["order"], 15);
    let path = matched["origins"][0]["filePath"].as_str().unwrap();
    assert!(path.contains("starter.jar!/META-INF/"));
    let from_file = e
        .call("read_file", json!({"file_path":path}), Default::default())
        .await?;
    assert!(from_file.to_string().contains("lib.Match"));
    let result = e
        .call(TOOL, json!({"className":"Need"}), Default::default())
        .await?;
    let missing = row(&result, "lib.Need");
    assert_eq!(missing["decision"], "unknown", "{result}");
    assert_eq!(missing["conditions"][0]["status"], "unknown");
    let disabled = e
        .call(TOOL, json!({"includeLibraries":false}), Default::default())
        .await?;
    assert_eq!(disabled["total"], 0);
    assert!(!root.join("executed").exists());
    Ok(())
}

#[tokio::test]
async fn condition_evidence_tracks_property_profiles_and_never_echoes_values() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    put(
        root,
        IMPORTS,
        "demo.Storage\ndemo.Defaults\ndemo.Fallback\ndemo.Opaque\n",
    )?;
    put(
        root,
        "App.java",
        r#"package demo;
import org.springframework.boot.autoconfigure.*;
import org.springframework.boot.autoconfigure.condition.*;
import org.springframework.stereotype.Service;
@SpringBootApplication class App {}
@Service class Driver {}
@AutoConfiguration(before=Defaults.class, afterName="demo.Fallback")
@ConditionalOnClass(Driver.class)
@ConditionalOnProperty(prefix="db",name="enabled",havingValue="yes-confidential")
class Storage {}
@AutoConfigureOrder(22)
@ConditionalOnProperty(name="abc.opt-in",matchIfMissing=true)
class Defaults {}
@ConditionalOnMissingClass("demo.Driver")
@ConditionalOnMissingBean(Driver.class)
class Fallback {}
@ConditionalOnProperty(prefix="db", name="password")
class Opaque {}"#,
    )?;
    put(
        root,
        "application.properties",
        "db.enabled=no-private\ndb.password=${PRIVATE_ENV}\n",
    )?;
    put(
        root,
        "application-prod.yml",
        "db:\n  enabled: yes-confidential\nspring:\n  autoconfigure:\n    exclude:\n      - demo.Defaults\n",
    )?;
    let e = open(root)?;
    let prod = e
        .call(
            TOOL,
            json!({"profile":"prod","includeLibraries":false}),
            Default::default(),
        )
        .await?;
    assert_eq!(prod["total"], 4, "{prod}");
    assert_eq!(prod["valuesIncluded"], false);
    for hidden in ["no-private", "yes-confidential", "PRIVATE_ENV"] {
        assert!(!prod.to_string().contains(hidden), "{prod}");
    }
    let storage = row(&prod, "demo.Storage");
    assert_eq!(storage["decision"], "candidate", "{storage}");
    assert_eq!(storage["before"], json!(["demo.Defaults"]));
    assert_eq!(storage["after"], json!(["demo.Fallback"]));
    let conditions = storage["conditions"].as_array().unwrap();
    assert!(
        conditions
            .iter()
            .any(|c| c["kind"] == "ConditionalOnClass" && c["status"] == "matched")
    );
    let key = conditions
        .iter()
        .find(|c| c["kind"] == "ConditionalOnProperty")
        .unwrap();
    assert_eq!(key["key"], "db.enabled");
    assert_eq!(key["status"], "matched");
    assert_eq!(key["definitions"][0]["filePath"], "application-prod.yml");
    let defaults = row(&prod, "demo.Defaults");
    assert_eq!(defaults["decision"], "excluded", "{defaults}");
    assert_eq!(defaults["order"], 22);
    assert_eq!(
        defaults["exclusions"][0]["kind"],
        "spring.autoconfigure.exclude"
    );
    let fallback = row(&prod, "demo.Fallback");
    assert_eq!(fallback["decision"], "conditionsNotMet");
    let bean = fallback["conditions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "ConditionalOnMissingBean")
        .unwrap();
    assert_eq!(bean["status"], "unknown");
    assert_eq!(bean["beanCandidates"][0]["name"], "driver");
    assert_eq!(row(&prod, "demo.Opaque")["decision"], "unknown");
    let dev = e
        .call(
            TOOL,
            json!({"includeLibraries":false,"profile":"dev","property":"db.enabled"}),
            Default::default(),
        )
        .await?;
    assert_eq!(dev["total"], 1);
    assert_eq!(row(&dev, "demo.Storage")["decision"], "conditionsNotMet");
    let partial = e
        .call(
            TOOL,
            json!({"includeLibraries":false,"className":"Storage"}),
            Default::default(),
        )
        .await?;
    assert_eq!(row(&partial, "demo.Storage")["decision"], "unknown");
    let dev = e
        .call(
            TOOL,
            json!({"includeLibraries":false,"profile":"dev","limit":1}),
            Default::default(),
        )
        .await?;
    assert_eq!(dev["nextOffset"], 1);
    assert_eq!(
        row(&dev, "demo.Defaults")["conditions"][0]["status"],
        "matchedByDefault"
    );
    assert_eq!(row(&dev, "demo.Defaults")["decision"], "candidate");
    Ok(())
}

#[tokio::test]
async fn boot_class_literals_use_sdk_imports_and_respect_local_shadowing() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    put(root, IMPORTS, "demo.Real\nlocal.Shadow\n")?;
    put(
        root,
        "Real.java",
        r#"package demo;
import java.util.*;
import org.springframework.boot.autoconfigure.condition.*;
@ConditionalOnClass({String.class, Map.class}) class Real {}"#,
    )?;
    put(
        root,
        "Shadow.java",
        r#"package local;
import org.springframework.boot.autoconfigure.condition.*;
class String {}
@ConditionalOnClass(String.class) class Shadow {}"#,
    )?;
    let e = open(root)?;
    let result = e
        .call(
            TOOL,
            json!({"requiresClass":"java.lang.String"}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["total"], 1, "{result}");
    let real = row(&result, "demo.Real");
    assert_eq!(real["decision"], "candidate");
    assert!(
        real["conditions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["className"] == "java.util.Map" && c["status"] == "matched"),
        "{real}"
    );
    let local = e
        .call(
            TOOL,
            json!({"requiresClass":"local.String"}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        row(&local, "local.Shadow")["conditions"][0]["status"],
        "matched"
    );
    Ok(())
}

#[tokio::test]
async fn kotlin_boot_imports_exclusions_and_unknown_conditions_preserve_evidence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    put(
        root,
        "src/main/resources/META-INF/spring.factories",
        &format!("{ENABLE}=app.Skip,app.Uncertain\n"),
    )?;
    put(
        root,
        "Main.kt",
        r#"package app
import org.springframework.boot.autoconfigure.*
import org.springframework.boot.autoconfigure.condition.ConditionalOnExpression
import org.springframework.boot.autoconfigure.condition.ConditionalOnClass as Needs
@SpringBootApplication(exclude=[Skip::class])
@ImportAutoConfiguration(classes=[Extra::class])
class Main
class Skip
class Local
@Needs(Local::class)
class Extra
@ConditionalOnExpression("secret-expression")
class Uncertain
"#,
    )?;
    let e = open(root)?;
    let data = e
        .call(TOOL, json!({"includeLibraries":false}), Default::default())
        .await?;
    assert_eq!(data["application"], "app.Main", "{data}");
    assert_eq!(row(&data, "app.Skip")["decision"], "excluded");
    let extra = row(&data, "app.Extra");
    assert_eq!(extra["conditions"][0]["className"], "app.Local", "{extra}");
    assert_eq!(extra["conditions"][0]["status"], "matched");
    assert_eq!(row(&data, "app.Uncertain")["decision"], "unknown");
    assert!(!data.to_string().contains("secret-expression"));
    let edits = rivo_engine::Engine::new(
        &[root.to_owned()],
        rivo_engine::Config {
            profile: rivo_engine::Profile::Development,
            enhanced: true,
            ..Default::default()
        },
    )?;
    let options = json!({"files":["Main.kt"],"optimizeImports":true});
    edits
        .call("reformat_file", options.clone(), Default::default())
        .await?;
    let formatted = fs::read_to_string(root.join("Main.kt"))?;
    assert!(formatted.contains("class Main\nclass Skip"), "{formatted}");
    assert!(!formatted.contains("Main()"));
    assert_eq!(
        edits
            .call("reformat_file", options, Default::default())
            .await?,
        "ok"
    );
    let after = edits
        .call(TOOL, json!({"includeLibraries":false}), Default::default())
        .await?;
    assert_eq!(after, data);
    for invalid in [
        json!({"profile":"../dev"}),
        json!({"limit":0}),
        json!({"className":"a/Bad"}),
    ] {
        assert!(e.call(TOOL, invalid, Default::default()).await.is_err());
    }
    Ok(())
}
