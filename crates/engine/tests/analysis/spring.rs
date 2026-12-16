//! Spring beans are resolved from source in a read-only Java 8 workspace.
use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Arc};

pub(super) fn open(dir: &Path) -> Result<Arc<Engine>> {
    Engine::new(
        &[dir.to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )
}

async fn find(e: &Arc<Engine>, args: Value) -> Result<Value> {
    e.call("find_spring_beans", args, Default::default()).await
}

#[tokio::test]
async fn bean_origins_aliases_qualifiers_and_primary_selection_are_distinct() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::write(
        root.join("pom.xml"),
        "<project><properties><java.version>1.8</java.version></properties></project>",
    )?;
    fs::write(
        root.join("Service.java"),
        r#"package shop;
import org.springframework.stereotype.*;
import org.springframework.context.annotation.*;
import org.springframework.beans.factory.annotation.*;
interface Store {}
@Service("archive") @Profile("old") class Archive implements Store {}
@Repository @Primary class MainStore implements Store {}
@Component class Report {
    private final Store input;
    @Autowired Store live;
    @Autowired @Qualifier("absent") Store missing;
    Report(@Qualifier("archive") Store input) { this.input=input; }
}
@Configuration class Config {
    @Bean(name={"cached","replica"}) Store cachedStore() { return new Archive(); }
}
"#,
    )?;
    let strict = Engine::new(&[root.to_owned()], Default::default())?;
    assert!(!strict.exposed("find_spring_beans"));
    let e = open(root)?;
    let stores = find(&e, json!({"type":"shop.Store"})).await?;
    assert_eq!(stores["total"], 3, "{stores}");
    assert!(
        stores["beans"]
            .as_array()
            .unwrap()
            .iter()
            .all(|b| b["filePath"] == "Service.java" && b["line"].is_number())
    );
    let alias = find(&e, json!({"name":"replica"})).await?;
    assert_eq!(alias["beans"][0]["symbol"], "shop.Config.cachedStore()");
    let old = find(&e, json!({"name":"archive"})).await?;
    assert_eq!(old["beans"][0]["profiles"], json!(["old"]));
    let report = find(&e, json!({"type":"shop.Report"})).await?;
    let injections = report["beans"][0]["dependencies"].as_array().unwrap();
    assert_eq!(injections.len(), 3, "{report}");
    let injection = |n: &str| injections.iter().find(|i| i["name"] == n).unwrap();
    assert_eq!(injection("input")["selected"], "archive");
    assert_eq!(injection("input")["reason"], "qualifier");
    assert_eq!(injection("live")["reason"], "primary");
    assert_eq!(injection("live")["selected"], "mainStore");
    assert_eq!(injection("missing")["status"], "unresolved");
    assert!(injection("missing")["selected"].is_null());
    let page = find(&e, json!({"type":"Store","limit":1,"offset":1})).await?;
    assert_eq!(page["beans"].as_array().unwrap().len(), 1);
    assert_eq!(page["total"], 3);
    Ok(())
}

#[tokio::test]
async fn kotlin_consumers_custom_stereotypes_and_mapper_scanning_are_source_linked() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(
        root.join("App.java"),
        r#"package d;
import org.mybatis.spring.annotation.MapperScan;
import org.springframework.stereotype.Component;
@MapperScan("d.**.mapper") @Component class App {}
@Component @interface Adapter {}
@Adapter class URLReader {}
interface Store {}
@Component class One implements Store {}
@Component class Two implements Store {}
"#,
    )?;
    fs::write(
        root.join("Data.java"),
        "package d.system.mapper; public interface Data { int count(); }",
    )?;
    fs::write(
        root.join("Other.java"),
        "package other; import vendor.Service; @Service class Other {}",
    )?;
    fs::write(
        root.join("Use.kt"),
        "package d\nimport org.springframework.stereotype.Service\n@Service\nclass Use(private val store: Store, val data: d.system.mapper.Data)\n",
    )?;
    let e = open(root)?;
    let all = find(&e, json!({})).await?;
    assert_eq!(all["total"], 6, "{all}");
    let reader = find(&e, json!({"name":"URLReader"})).await?;
    assert_eq!(reader["beans"][0]["symbol"], "d.URLReader");
    let consumer = find(&e, json!({"type":"d.Use"})).await?;
    let deps = consumer["beans"][0]["dependencies"].as_array().unwrap();
    assert_eq!(deps[0]["status"], "ambiguous");
    assert!(deps[0]["selected"].is_null());
    assert_eq!(deps[1]["selected"], "data");
    let mapper = find(&e, json!({"name":"data"})).await?;
    assert_eq!(mapper["beans"][0]["origin"], "MapperScan");
    assert!(find(&e, json!({"limit":0})).await.is_err());
    Ok(())
}
