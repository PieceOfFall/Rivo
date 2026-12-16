use super::spring::open;
use anyhow::Result;
use serde_json::json;
use std::{fs, path::Path};

fn fixture(p: &Path) -> Result<()> {
    fs::create_dir_all(p.join("src/main/java/d"))?;
    fs::create_dir_all(p.join("src/test/java/d"))?;
    fs::create_dir_all(p.join("src/main/kotlin/d"))?;
    fs::write(
        p.join("pom.xml"),
        r#"<project><groupId>demo</groupId><artifactId>shop</artifactId>
<properties><java.version>1.8</java.version></properties>
<dependencies><dependency><groupId>org.springframework.boot</groupId><artifactId>spring-boot-starter-web</artifactId><version>2.7.18</version></dependency></dependencies></project>"#,
    )?;
    fs::write(
        p.join("src/main/java/d/Cart.java"),
        r#"package d;
import org.springframework.web.bind.annotation.*;
import org.springframework.boot.autoconfigure.SpringBootApplication;
@SpringBootApplication class App {
    public static void main(String[] args) {}
}
@RestController class Cart {
    @GetMapping("/cart") int total(int n) {
        return new Prices().price(n);
    }
    int total(String label) {
        return 888;
    }
}
"#,
    )?;
    fs::write(
        p.join("src/main/java/d/Prices.java"),
        r#"package d;
class Prices {
    int price(int quantity) {
        // 数量和单价 🧾
        return quantity * 5;
    }
    String price(String secret) { return "unrelatedValue"; }
}"#,
    )?;
    fs::write(
        p.join("src/main/kotlin/d/Helper.kt"),
        "package d\nclass Helper\n",
    )?;
    fs::write(
        p.join("src/test/java/d/PriceTests.java"),
        "package d;\nclass PriceTests {\n @org.junit.Test public void check(){ new Cart().total(4); }\n}\n",
    )?;
    fs::write(p.join("mvnw"), "#!/bin/sh\ntouch executed\n")?;
    Ok(())
}

#[tokio::test]
async fn project_map_includes_sources_entry_points_testing_and_framework_evidence() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    fixture(tmp.path())?;
    let e = open(tmp.path())?;
    let p = e
        .call("understand_project", json!({}), Default::default())
        .await?;
    assert_eq!(p["system"], "Maven", "{p}");
    assert_eq!(p["languages"]["java"], 3);
    assert_eq!(p["languages"]["kotlin"], 1);
    assert_eq!(p["testMethods"], 1);
    assert_eq!(p["modules"][0]["name"], "shop");
    assert_eq!(p["modules"][0]["javaVersion"], "1.8");
    assert_eq!(p["modules"][0]["sourceFiles"], 3);
    assert_eq!(p["modules"][0]["testFiles"], 1);
    assert_eq!(p["entryPoints"][0]["symbol"], "d.App.main(String[])");
    assert_eq!(p["httpEndpoints"], 1);
    assert!(
        p["frameworks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == "Spring Boot"
                && v["evidence"][0]["filePath"] == "src/main/java/d/Cart.java")
    );
    assert!(
        e.call(
            "understand_project",
            json!({"module":"wrong"}),
            Default::default()
        )
        .await
        .is_err()
    );
    assert!(!tmp.path().join("executed").exists());
    Ok(())
}

#[tokio::test]
async fn context_contains_only_the_selected_overload_its_calls_and_users_with_exact_source_ranges()
-> Result<()> {
    let tmp = tempfile::tempdir()?;
    fixture(tmp.path())?;
    let e = open(tmp.path())?;
    let full = e
        .call(
            "get_smart_context",
            json!({"symbolFqn":"d.Cart.total(int)","maxChars":3000}),
            Default::default(),
        )
        .await?;
    let chunks = full["snippets"].as_array().unwrap();
    assert_eq!(chunks[0]["symbol"], "d.Cart.total(int)", "{full}");
    assert_eq!(chunks[0]["reason"], "target");
    assert!(
        chunks
            .iter()
            .any(|c| c["reason"] == "callee" && c["symbol"] == "d.Prices.price(int)")
    );
    assert!(
        chunks
            .iter()
            .any(|c| c["reason"] == "test" && c["symbol"] == "d.PriceTests.check()")
    );
    assert!(!full.to_string().contains("unrelatedValue"));
    assert!(!full.to_string().contains("888"));
    let mut used = 0;
    for c in chunks {
        let text = c["text"].as_str().unwrap();
        used += text.chars().count();
        let src = fs::read_to_string(tmp.path().join(c["filePath"].as_str().unwrap()))?;
        let from = c["startByte"].as_u64().unwrap() as usize;
        let to = c["endByte"].as_u64().unwrap() as usize;
        assert_eq!(&src[from..to], text);
    }
    assert_eq!(full["usedChars"], used);
    let short = e
        .call(
            "get_smart_context",
            json!({"filePath":"src/main/java/d/Cart.java","line":9,"column":30,"maxChars":64}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        short["snippets"][0]["symbol"], "d.Prices.price(int)",
        "{short}"
    );
    assert!(short["usedChars"].as_u64().unwrap() <= 64);
    assert_eq!(short["truncated"], true);
    for invalid in [
        json!({"symbolFqn":"d.Cart.total"}),
        json!({"filePath":"../Prices.java","line":1,"column":1}),
        json!({"symbolFqn":"d.App","line":1}),
        json!({"symbolFqn":"d.App","maxChars":0}),
    ] {
        assert!(
            e.call("get_smart_context", invalid, Default::default())
                .await
                .is_err()
        );
    }
    Ok(())
}
