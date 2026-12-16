use super::spring::open;
use anyhow::Result;
use serde_json::json;
use std::{fs, path::Path, process::Command};

fn fixture(root: &Path) -> Result<()> {
    for p in ["src/main/java/d", "src/test/java/d", "src/main/resources"] {
        fs::create_dir_all(root.join(p))?;
    }
    fs::write(
        root.join("src/main/java/d/Api.java"),
        r#"package d;
import org.springframework.stereotype.Service;
import org.springframework.web.bind.annotation.*;
import org.springframework.beans.factory.annotation.*;
import org.apache.ibatis.annotations.Mapper;
@Mapper interface Items { String lookup(int id); String lookup(String key); }
interface Store { String find(int id); }
@Service("live") class Data implements Store {
    @Autowired Items items;
    public String find(int id) { return items.lookup(id); }
}
@Service("other") class Other implements Store {
    public String find(int id) { return "fixed"; }
}
@RestController @RequestMapping("/v1") class Api {
    @Autowired @Qualifier("live") Store store;
    @GetMapping("/items/{id}") String get(int id){ return store.find(id); }
}
@RestController class OtherApi {
    @Autowired @Qualifier("other") Store store;
    @GetMapping("/other") String get(int id){ return store.find(id); }
}
"#,
    )?;
    fs::write(
        root.join("src/test/java/d/ApiTests.java"),
        r#"package d;
import org.junit.Test;
class ApiTests {
    @Test public void integerCase(){ new Api().get(1); }
    @Test public void otherCase(){ new OtherApi().get(2); }
    @Test public void stringCase(){ Items items = null; items.lookup("id"); }
    @Test public void viaHelper(){ helper(); }
    private void helper(){ new Data().find(3); }
}"#,
    )?;
    fs::write(
        root.join("src/main/resources/Items.xml"),
        r#"<mapper namespace="d.Items">
<select id="lookup">select name from items where id=#{id}</select>
</mapper>"#,
    )?;
    Ok(())
}

#[tokio::test]
async fn impact_is_overload_specific_and_reverses_injected_receivers() -> Result<()> {
    let temp = tempfile::tempdir()?;
    fixture(temp.path())?;
    let e = open(temp.path())?;
    let args = json!({"symbolFqn":"d.Items.lookup(int)"});
    let impact = e
        .call("analyze_impact", args.clone(), Default::default())
        .await?;
    assert_eq!(impact["roots"][0]["symbol"], "d.Items.lookup(int)");
    assert_eq!(impact["endpoints"].as_array().unwrap().len(), 1, "{impact}");
    assert_eq!(impact["endpoints"][0]["path"], "/v1/items/{id}");
    assert!(
        impact["affected"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["symbol"] == "d.Data.find(int)")
    );
    assert!(
        !impact["affected"].to_string().contains("d.OtherApi"),
        "{impact}"
    );
    assert_eq!(impact["truncated"], false);
    let selected = e
        .call("find_affected_tests", args.clone(), Default::default())
        .await?;
    assert_eq!(selected["total"], 2, "{selected}");
    let tests = selected["tests"].as_array().unwrap();
    assert!(tests.iter().any(|t| t["method"] == "integerCase"));
    assert!(tests.iter().any(|t| t["method"] == "viaHelper"));
    for t in tests {
        assert_eq!(t["className"], "d.ApiTests");
        assert_eq!(t["path"][0], "d.Items.lookup(int)");
        assert_eq!(t["path"][1], "d.Data.find(int)");
        assert_eq!(t["path"].as_array().unwrap().last().unwrap(), &t["symbol"]);
    }
    let string = e
        .call(
            "find_affected_tests",
            json!({"symbolFqn":"d.Items.lookup(String)"}),
            Default::default(),
        )
        .await?;
    assert_eq!(string["total"], 1, "{string}");
    assert_eq!(string["tests"][0]["method"], "stringCase");
    let bounded = e
        .call(
            "analyze_impact",
            json!({"symbolFqn":"d.Items.lookup(int)","maxNodes":1}),
            Default::default(),
        )
        .await?;
    assert_eq!(bounded["truncated"], true);
    assert_eq!(bounded["affected"], json!([]));
    assert!(
        e.call(
            "analyze_impact",
            json!({"symbolFqn":"Items.lookup"}),
            Default::default()
        )
        .await
        .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn changed_mapper_files_select_the_correct_namespace_and_report_ambiguous_overloads()
-> Result<()> {
    let root = tempfile::tempdir()?;
    fixture(root.path())?;
    let e = open(root.path())?;
    let arg = json!({"filePaths":["src/main/resources/Items.xml"]});
    let r = e.call("analyze_impact", arg, Default::default()).await?;
    assert_eq!(r["roots"].as_array().unwrap().len(), 2, "{r}");
    assert!(
        r["warnings"]
            .to_string()
            .to_lowercase()
            .contains("overload")
    );
    assert_eq!(r["tests"].as_array().unwrap().len(), 3, "{r}");
    for args in [
        json!({"filePaths":["../outside.java"]}),
        json!({"filePaths":[]}),
        json!({"symbolFqn":"d.Data","filePaths":["a"]}),
    ] {
        assert!(
            e.call("analyze_impact", args, Default::default())
                .await
                .is_err()
        );
    }
    Ok(())
}

#[tokio::test]
async fn default_selection_includes_git_changes_and_an_empty_tree_has_no_implicit_runs()
-> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fixture(root)?;
    let git = |args: &[&str]| -> Result<()> {
        let o = Command::new("git").current_dir(root).args(args).output()?;
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        Ok(())
    };
    git(&["init", "-q"])?;
    git(&["add", "."])?;
    git(&[
        "-c",
        "user.name=test",
        "-c",
        "user.email=test@localhost",
        "commit",
        "-qm",
        "base",
    ])?;
    let e = open(root)?;
    let clean = e
        .call("find_affected_tests", json!({}), Default::default())
        .await?;
    assert_eq!(clean["total"], 0);
    let file = root.join("src/main/resources/Items.xml");
    fs::write(
        &file,
        fs::read_to_string(&file)?.replace("select name", "select title"),
    )?;
    let changed = e
        .call(
            "find_affected_tests",
            json!({"limit":1}),
            Default::default(),
        )
        .await?;
    assert_eq!(changed["total"], 3, "{changed}");
    assert_eq!(changed["nextOffset"], 1);
    assert_eq!(changed["tests"].as_array().unwrap().len(), 1);
    assert_eq!(
        changed["changedFiles"],
        json!(["src/main/resources/Items.xml"])
    );
    Ok(())
}

#[tokio::test]
async fn explicit_paths_use_the_latest_content_even_before_watcher_delivery() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("Source.java");
    fs::write(&file, "class Source { int old00(){return 1;} }")?;
    let e = open(dir.path())?;
    let args = json!({"filePaths":["Source.java"]});
    e.call("analyze_impact", args.clone(), Default::default())
        .await?;
    for n in 0..32 {
        let name = format!("new{n:02}");
        fs::write(
            &file,
            format!("class Source {{ int {name}(){{return 1;}} }}"),
        )?;
        let now = e
            .call("analyze_impact", args.clone(), Default::default())
            .await?;
        assert!(
            now["roots"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["symbol"] == format!("Source.{name}()")),
            "{n} {now}"
        );
    }
    Ok(())
}
