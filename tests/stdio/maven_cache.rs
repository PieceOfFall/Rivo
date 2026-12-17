use super::Client;
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn query(c: &mut Client, id: i32, name: &str, args: Value) -> Result<Value> {
    let v = c.call(id, name, args)?;
    assert!(v["isError"] != true, "{v}");
    let text = v["content"][0]["text"].as_str().unwrap();
    Ok(serde_json::from_str(text)?)
}

#[test]
fn changed_pom_and_newly_cached_jar_are_observed_without_restarting() -> Result<()> {
    let Ok(jdk) = std::env::var("JAVA_HOME") else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("project");
    let repo = tmp.path().join("repository");
    let file = root.join("pom.xml");
    let meta = tmp.path().join("META-INF");
    fs::create_dir_all(&root)?;
    fs::create_dir(&meta)?;
    let pom = |v: u8| {
        format!(
            r#"<project><groupId>example</groupId><artifactId>app</artifactId><version>1</version>
       <dependencies><dependency><groupId>sample</groupId><artifactId>lib</artifactId><version>{v}</version></dependency></dependencies></project>"#
        )
    };
    let install = |v: u8| -> Result<()> {
        let dir = repo.join(format!("sample/lib/{v}"));
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join(format!("lib-{v}.pom")),
            format!(
                "<project><groupId>sample</groupId><artifactId>lib</artifactId><version>{v}</version></project>"
            ),
        )?;
        fs::write(
            meta.join("spring.factories"),
            format!(
                "org.springframework.boot.autoconfigure.EnableAutoConfiguration=sample.Config{v}\n"
            ),
        )?;
        assert!(
            Command::new(Path::new(&jdk).join("bin/jar"))
                .current_dir(tmp.path())
                .arg("cf")
                .arg(dir.join(format!("lib-{v}.jar")))
                .arg("META-INF")
                .status()?
                .success()
        );
        Ok(())
    };
    install(1)?;
    fs::write(&file, pom(1))?;
    let saved = fs::metadata(&file)?.modified()?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_rivo"));
    command
        .env("RIVO_MAVEN_REPO", &repo)
        .env("RIVO_JAVA_HOME", tmp.path().join("no-jdk"));
    let mut mcp = Client::start(&root, &["--enhanced"], command)?;
    let dep = "analyze_dependencies";
    let trace = "trace_spring_autoconfiguration";
    let opts = json!({"classpath":"compile","library":"sample:lib"});
    let old = query(&mut mcp, 2, dep, opts.clone())?;
    assert_eq!(old["libraries"]["items"][0]["jarAvailable"], true);
    assert_eq!(
        query(&mut mcp, 3, trace, json!({}))?["items"][0]["className"],
        "sample.Config1"
    );
    fs::write(&file, pom(2))?;
    fs::OpenOptions::new()
        .write(true)
        .open(&file)?
        .set_modified(saved)?;
    let next = query(&mut mcp, 4, dep, opts.clone())?;
    assert_eq!(next["libraries"]["items"][0]["version"], "2", "{next}");
    assert_eq!(next["libraries"]["items"][0]["jarAvailable"], false);
    let empty = query(&mut mcp, 5, trace, json!({}))?;
    assert_eq!(empty["total"], 0, "{empty}");
    install(2)?;
    let ready = query(&mut mcp, 6, dep, opts)?;
    assert_eq!(ready["libraries"]["items"][0]["jarAvailable"], true);
    assert_eq!(ready["libraries"]["items"][0]["descriptorAvailable"], true);
    assert_eq!(
        query(&mut mcp, 7, trace, json!({}))?["items"][0]["className"],
        "sample.Config2"
    );
    // Attach sources after a warm search, then replace the same source JAR
    // without changing its timestamp. A cached declaration must disappear.
    let folder = repo.join("sample/lib/2");
    let src = folder.join("lib-2-sources.jar");
    let package = tmp.path().join("sample");
    fs::create_dir_all(&package)?;
    let attach = |fn_name: &str| -> Result<()> {
        fs::write(
            package.join("Config2.java"),
            format!("package sample; public class Config2 {{ public void {fn_name}() {{}} }}"),
        )?;
        assert!(
            Command::new(Path::new(&jdk).join("bin/jar"))
                .current_dir(tmp.path())
                .arg("c0f")
                .arg(&src)
                .arg("sample")
                .status()?
                .success()
        );
        Ok(())
    };
    let lookup = |client: &mut Client, id: i32, method: &str| {
        query(
            client,
            id,
            "search_symbol",
            json!({"q":format!("sample.Config2.{method}"),"include_external":true}),
        )
    };
    assert_eq!(lookup(&mut mcp, 8, "first")?["items"], json!([]));
    attach("first")?;
    #[cfg(unix)]
    let saved = fs::metadata(&src)?.modified()?;
    for id in [9, 10] {
        let result = lookup(&mut mcp, id, "first")?;
        assert_eq!(result["items"].as_array().unwrap().len(), 1, "{result}");
        assert!(
            result["items"][0]["filePath"]
                .as_str()
                .unwrap()
                .ends_with("lib-2-sources.jar!/sample/Config2.java")
        );
    }
    attach("other")?;
    #[cfg(unix)]
    fs::OpenOptions::new()
        .write(true)
        .open(&src)?
        .set_modified(saved)?;
    assert_eq!(lookup(&mut mcp, 11, "first")?["items"], json!([]));
    assert_eq!(
        lookup(&mut mcp, 12, "other")?["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    install(3)?;
    let jar = folder.join("lib-2.jar");
    #[cfg(unix)]
    let modified = fs::metadata(&jar)?.modified()?;
    fs::copy(repo.join("sample/lib/3/lib-3.jar"), &jar)?;
    #[cfg(unix)]
    fs::OpenOptions::new()
        .write(true)
        .open(&jar)?
        .set_modified(modified)?;
    assert_eq!(
        query(&mut mcp, 13, trace, json!({}))?["items"][0]["className"],
        "sample.Config3"
    );
    Ok(())
}

#[test]
fn broad_member_search_keeps_exact_case_first_and_honors_path_exclusions() -> Result<()> {
    let Ok(jdk) = std::env::var("JAVA_HOME") else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("app");
    fs::create_dir_all(root.join("lib"))?;
    let mut code = String::from("package memo;\n");
    for n in 0..350 {
        let method = match n {
            5 => "LOOKUPVALUE",
            80 => "lookupValue",
            108 => "lookupValueCopy",
            125 => "计算值",
            _ => "unrelated",
        };
        code.push_str(&format!(
            "class Member{n} {{ int {method}() {{ return {n}; }} }}\n"
        ));
    }
    fs::write(tmp.path().join("Members.java"), code)?;
    let tool = |name: &str| Command::new(Path::new(&jdk).join("bin").join(name));
    assert!(
        tool("javac")
            .current_dir(tmp.path())
            .args(["-encoding", "UTF-8", "-d", ".", "Members.java"])
            .status()?
            .success()
    );
    assert!(
        tool("jar")
            .current_dir(tmp.path())
            .args(["cf", "app/lib/many.jar", "memo"])
            .status()?
            .success()
    );
    // The pinned IDEA provider compares the folded local name before
    // its match degree. Enhanced archive lookup has its own literal order.
    let mut strict = Command::new(env!("CARGO_BIN_EXE_rivo"));
    strict.env("RIVO_JAVA_HOME", tmp.path().join("no-jdk"));
    let mut idea = Client::start(&root, &[], strict)?;
    for (id, term, expected) in [
        (2, "lookupValue", vec![80, 5, 108]),
        (3, "LOOKUPVALUE", vec![5, 80, 108]),
        (4, "MBer123", vec![]),
        (5, "memo.Member80.lookupValue", vec![80]),
    ] {
        let value = query(
            &mut idea,
            id,
            "search_symbol",
            json!({"q":term,"include_external":true}),
        )?;
        let expected = expected
            .into_iter()
            .map(|n| json!({"filePath":format!("lib/many.jar!/memo/Member{n}.class")}))
            .collect::<Vec<_>>();
        assert_eq!(value, json!({"items": expected}), "{term}");
    }
    drop(idea);
    let mut command = Command::new(env!("CARGO_BIN_EXE_rivo"));
    command.env("RIVO_JAVA_HOME", tmp.path().join("no-jdk"));
    let mut mcp = Client::start(&root, &["--enhanced"], command)?;
    for (i, term, exclude, expected) in [
        (2, "lookupValue", "!**/not_here.class", vec![80, 108, 5]),
        (3, "LOOKUPVALUE", "!**/Member108.class", vec![5, 80]),
        (4, "计算值", "!**/Member5.class", vec![125]),
        (5, "lookupValue", "!**/Member80.class", vec![108, 5]),
        (6, "missingMember", "!**/Member108.class", vec![]),
        (7, "MeMo.Member80", "!**/Member8.class", vec![80]),
        (8, "meMber80.LooKUpValue", "!**/Member8.class", vec![80]),
        (9, "memo.Member125.计算值", "!**/Member1.class", vec![125]),
        (10, "MBer123", "!**/Member9.class", vec![123]),
        (11, "memo.Member125.计算值", "!**/Member125.class", vec![]),
    ] {
        let value = query(
            &mut mcp,
            i,
            "search_symbol",
            json!({"q":term,"paths":[exclude],"include_external":true}),
        )?;
        let names = value["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["filePath"].as_str().unwrap().rsplit('/').next().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            expected
                .iter()
                .map(|n| format!("Member{n}.class"))
                .collect::<Vec<_>>(),
            "{value}"
        );
        assert!(value.get("partialResultReason").is_none());
    }
    Ok(())
}

#[test]
fn reactor_coordinate_changes_override_cached_repository_artifacts_immediately() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("reactor");
    let repo = tmp.path().join("repo");
    let pom = |artifact: &str, version: u8, extra: &str| {
        format!(
            "<project><groupId>lab</groupId><artifactId>{artifact}</artifactId><version>{version}</version>{extra}</project>"
        )
    };
    fs::create_dir_all(root.join("consumer"))?;
    fs::create_dir_all(root.join("producer"))?;
    fs::create_dir_all(repo.join("lab/lib/1"))?;
    fs::write(
        root.join("pom.xml"),
        pom(
            "root",
            1,
            "<packaging>pom</packaging><modules><module>consumer</module><module>producer</module></modules>",
        ),
    )?;
    fs::write(
        root.join("consumer/pom.xml"),
        pom(
            "consumer",
            1,
            "<dependencies><dependency><groupId>lab</groupId><artifactId>lib</artifactId><version>1</version></dependency></dependencies>",
        ),
    )?;
    let producer = root.join("producer/pom.xml");
    fs::write(&producer, pom("lib", 2, ""))?;
    fs::write(repo.join("lab/lib/1/lib-1.pom"), pom("lib", 1, ""))?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_rivo"));
    command.env("RIVO_MAVEN_REPO", repo);
    let mut mcp = Client::start(&root, &["--enhanced"], command)?;
    for (id, version, expected) in [(2, 2, 1), (3, 1, 0), (4, 2, 1)] {
        fs::write(&producer, pom("lib", version, ""))?;
        let report = query(
            &mut mcp,
            id,
            "analyze_dependencies",
            json!({"module":"consumer","resolveLibraries":true}),
        )?;
        assert_eq!(
            report["libraries"]["total"], expected,
            "sibling version {version}"
        );
    }
    Ok(())
}
