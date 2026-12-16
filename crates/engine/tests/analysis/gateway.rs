//! The gateway and the application can use unrelated module names. Only
//! Spring service IDs should join a route to a local handler.
use super::spring::open;
use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, path::Path};
const TOOL: &str = "trace_gateway_route";

fn put(root: &Path, file: &str, data: &str) -> Result<()> {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, data)?;
    Ok(())
}

fn services() -> Result<tempfile::TempDir> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    put(
        root,
        "pom.xml",
        r#"<project><artifactId>cloud</artifactId><properties><java.version>1.8</java.version></properties>
       <modules><module>edge</module><module>store</module><module>shadow</module></modules></project>"#,
    )?;
    for module in ["edge", "store", "shadow"] {
        put(
            root,
            &format!("{module}/pom.xml"),
            &format!("<project><artifactId>{module}</artifactId></project>"),
        )?;
    }
    put(
        root,
        "store/src/main/resources/application.properties",
        "spring.application.name=inventory\nserver.servlet.context-path=/backend\nspring.mvc.servlet.path=/rest\n",
    )?;
    put(
        root,
        "shadow/src/main/resources/application.yml",
        "spring.application.name: wrong-app\n",
    )?;
    put(
        root,
        "store/src/main/java/catalog/Api.java",
        r#"package catalog;
import org.springframework.web.bind.annotation.*;
import org.springframework.beans.factory.annotation.Autowired;
import org.apache.ibatis.annotations.Mapper;
@RestController class Api {
    @Autowired ItemsMapper items;
    @GetMapping("/items/{id}") String read(@PathVariable int id) { return items.get(id); }
}
@Mapper interface ItemsMapper { String get(int id); }
"#,
    )?;
    put(
        root,
        "store/src/main/resources/Items.xml",
        r#"<mapper namespace="catalog.ItemsMapper"><select id="get">select name from goods where id=#{id}</select></mapper>"#,
    )?;
    put(
        root,
        "shadow/src/main/java/Shadow.java",
        r#"import org.springframework.web.bind.annotation.*;
@RestController class Shadow { @GetMapping("/items/42") void wrong() {} }"#,
    )?;
    Ok(tmp)
}

async fn trace(e: &std::sync::Arc<Engine>, args: Value) -> Result<Value> {
    e.call(TOOL, args, Default::default()).await
}

#[tokio::test]
async fn java8_gateway_follows_filters_then_scopes_specificity_and_sql_to_target_service()
-> Result<()> {
    let tmp = services()?;
    let root = tmp.path();
    let file = "edge/src/main/resources/application.yml";
    put(
        root,
        file,
        r#"spring:
  application:
    name: facade
  cloud:
    gateway:
      routes:
        - id: items
          uri: lb://inventory
          predicates:
            - Path=/public/items/**,/public/catalog/**
            - Method=GET,HEAD
          filters:
            - StripPrefix=1
            - PrefixPath=/backend/rest
            - AddRequestHeader=X-Session,PRIVATE_HEADER_SAMPLE
"#,
    )?;
    let strict = Engine::new(&[root.to_path_buf()], Config::default())?;
    assert!(!strict.exposed(TOOL));
    let app = open(root)?;
    let result = trace(
        &app,
        json!({"path":"/public/items/42?key=PRIVATE_TOKEN","httpMethod":"GET"}),
    )
    .await?;
    assert_eq!(result["total"], 1, "{result}");
    let item = &result["items"][0];
    assert_eq!(item["routeId"], "items");
    assert_eq!(item["status"], "match");
    assert_eq!(item["filePath"], file);
    assert_eq!(item["line"], 7);
    assert_eq!(item["gatewayModule"], "edge");
    assert_eq!(item["service"], "inventory");
    assert_eq!(item["targetModule"], "store");
    assert_eq!(item["rewrittenPath"], "/backend/rest/items/42");
    assert_eq!(item["handlerPath"], "/items/42");
    assert_eq!(item["filters"][0]["line"], 13);
    assert_eq!(
        item["handlers"][0]["handler"]["symbol"], "catalog.Api.read(int)",
        "{result}"
    );
    assert!(
        item["handlers"][0]["sql"][0]["text"]
            .as_str()
            .unwrap()
            .contains("from goods"),
        "{result}"
    );
    assert!(!result.to_string().contains("PRIVATE_"));
    for args in [
        json!({"path":"/public/items/42","httpMethod":"POST"}),
        json!({"path":"/unknown"}),
        json!({"routeId":"other"}),
    ] {
        assert_eq!(trace(&app, args).await?["total"], 0);
    }
    Ok(())
}

#[tokio::test]
async fn named_rewrites_and_profiled_properties_preserve_rule_order_and_uncertainty() -> Result<()>
{
    let tmp = services()?;
    let root = tmp.path();
    put(
        root,
        "edge/src/main/resources/application-dev.properties",
        r#"spring.cloud.gateway.server.webflux.routes[0].id=catchall
spring.cloud.gateway.server.webflux.routes[0].uri=https://name:PRIVATE_PASSWORD@example.test/private?key=PRIVATE_TOKEN
spring.cloud.gateway.server.webflux.routes[0].predicates[0]=Path=/**
spring.cloud.gateway.server.webflux.routes[0].order=5
spring.cloud.gateway.server.webflux.routes[1].id=products
spring.cloud.gateway.server.webflux.routes[1].order=-1
spring.cloud.gateway.server.webflux.routes[1].uri=lb://inventory
spring.cloud.gateway.server.webflux.routes[1].predicates[0].name=Path
spring.cloud.gateway.server.webflux.routes[1].predicates[0].args.patterns[0]=/v1/{item}
spring.cloud.gateway.server.webflux.routes[1].predicates[1]=Host=*.example.test
spring.cloud.gateway.server.webflux.routes[1].filters[0].name=RewritePath
spring.cloud.gateway.server.webflux.routes[1].filters[0].args.regexp=/v1/(?<id>[0-9]+)
spring.cloud.gateway.server.webflux.routes[1].filters[0].args.replacement=/backend/rest/items/${id}
"#,
    )?;
    let app = open(root)?;
    let mut args = json!({"path":"/v1/42","httpMethod":"GET","host":"api.example.test","profile":"dev","limit":1,"depth":0});
    let a = trace(&app, args.clone()).await?;
    assert_eq!(a["total"], 2, "{a}");
    assert_eq!(a["nextOffset"], 1);
    let item = &a["items"][0];
    assert_eq!(item["routeId"], "products");
    assert_eq!(item["status"], "match");
    assert_eq!(item["handlerPath"], "/items/42", "{item}");
    assert_eq!(item["handlers"][0]["sql"], json!([]));
    args["offset"] = 1.into();
    let b = trace(&app, args.clone()).await?;
    assert_eq!(b["items"][0]["routeId"], "catchall");
    assert_eq!(b["items"][0]["resolution"], "external");
    assert!(b["items"][0]["handlers"].as_array().unwrap().is_empty());
    assert!(!b.to_string().contains("PRIVATE_"));
    args["profile"] = "prod".into();
    assert_eq!(trace(&app, args).await?["total"], 0);
    let c = trace(&app, json!({"path":"/v1/42","routeId":"products"})).await?;
    assert_eq!(c["items"][0]["status"], "conditional", "{c}");
    let d = trace(
        &app,
        json!({"path":"/v1/42","host":"wrong.test","profile":"dev","routeId":"products"}),
    )
    .await?;
    assert_eq!(d["total"], 0);
    Ok(())
}

#[tokio::test]
async fn gateway_defaults_interleave_with_route_filters_and_prefix_is_applied_once_per_exchange()
-> Result<()> {
    let tmp = services()?;
    put(
        tmp.path(),
        "edge/src/main/resources/application.yml",
        r#"spring.cloud.gateway:
  default-filters:
    - PrefixPath=/front
    - PrefixPath=/global
  routes:
    - id: mixed
      uri: lb://inventory
      predicates:
        - Path=/public/**
      filters:
        - StripPrefix=1
        - PrefixPath=/local
"#,
    )?;
    let engine = open(tmp.path())?;
    let result = trace(
        &engine,
        json!({"path":"/public/item/42","httpMethod":"GET"}),
    )
    .await?;
    let row = &result["items"][0];
    assert_eq!(row["rewrittenPath"], "/public/item/42", "{result}");
    let steps = row["filters"].as_array().unwrap();
    assert_eq!(
        steps
            .iter()
            .map(|step| step["defaultFilter"].as_bool().unwrap())
            .collect::<Vec<_>>(),
        [true, false, true, false]
    );
    assert_eq!(steps[0]["path"], "/front/public/item/42");
    assert_eq!(steps[1]["path"], "/public/item/42");
    assert!(steps[2]["skipped"] == true && steps[3]["skipped"] == true);
    Ok(())
}

#[tokio::test]
async fn unknown_filters_and_duplicate_service_names_do_not_invent_handlers() -> Result<()> {
    let tmp = services()?;
    let root = tmp.path();
    put(
        root,
        "edge/src/main/resources/application.yaml",
        r#"spring.cloud.gateway.routes:
  - id: custom
    uri: lb://inventory
    predicates:
      - Path=/items/{id}
      - Header=X-Test,DO_NOT_LEAK_HEADER
    filters:
      - ProjectSpecificFilter=DO_NOT_LEAK_CONFIG
  - id: local
    uri: lb://inventory
    predicates:
      - Path=/items/{id}
    filters:
      - PrefixPath=/backend/rest
"#,
    )?;
    let app = open(root)?;
    let request = json!({"path":"/items/42","httpMethod":"GET"});
    let result = trace(&app, request.clone()).await?;
    assert_eq!(result["total"], 2);
    let first = &result["items"][0];
    assert_eq!(first["status"], "conditional");
    assert_eq!(first["resolution"], "unknownPath");
    assert_eq!(first["handlers"], json!([]));
    assert_eq!(result["items"][1]["resolution"], "local");
    assert!(!result.to_string().contains("DO_NOT_LEAK"));
    put(
        root,
        "shadow/src/main/resources/application.yml",
        "spring.application.name: inventory\n",
    )?;
    let next = trace(&app, request).await?;
    assert_eq!(next["items"][1]["resolution"], "ambiguousService");
    assert_eq!(next["items"][1]["handlers"], json!([]));
    for invalid in [
        json!({"path":"https://invalid"}),
        json!({"path":"/","limit":0}),
        json!({"profile":"../dev"}),
        json!({"host":"user:secret@example.net"}),
    ] {
        assert!(trace(&app, invalid).await.is_err());
    }
    Ok(())
}
