use super::spring::open;
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;

const TOOL: &str = "trace_data_flow";
fn sample() -> Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Rates.java"),
        r#"package d;
class Rates {
    int twice(int amount) {
        int value = amount * 2;
        return value;
    }
    int twice(String secret) {
        return 404;
    }
}"#,
    )?;
    fs::write(
        dir.path().join("Orders.java"),
        r#"package d;
class Orders {
    Rates rates = new Rates();
    int total(int count) {
        int quoted = rates.twice(count);
        return quoted + 5;
    }
    int separate(int unrelated) {
        return rates.twice(unrelated);
    }
    int replaced(int previous) {
        int value = previous;
        value = 4;
        return value;
    }
    int uncertain(int input, boolean change) {
        int score = input;
        if (change) score = 1;
        return score;
    }
}
"#,
    )?;
    Ok(dir)
}
fn has(data: &Value, key: &str, v: &str) -> bool {
    data["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n[key] == v)
}
#[tokio::test]
async fn cross_method_backward_and_forward_traces_keep_call_sites_separate() -> Result<()> {
    let tmp = sample()?;
    let e = open(tmp.path())?;
    for forward in [false, true] {
        let mut args = json!({"symbolFqn":"d.Orders.total(int)"});
        if forward {
            args["direction"] = json!("forward");
            args["parameter"] = json!("count");
        }
        let r = e.call(TOOL, args, Default::default()).await?;
        assert_eq!(r["truncated"], false, "{r}");
        for name in ["count", "amount", "quoted", "value"] {
            assert!(has(&r, "name", name), "{name}: {r}");
        }
        assert!(has(&r, "symbol", "d.Orders.total(int)"));
        assert!(has(&r, "symbol", "d.Rates.twice(int)"));
        for kind in ["argument", "initialize", "return", "callResult"] {
            assert!(
                r["edges"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["kind"] == kind),
                "{kind} {r}"
            );
        }
        assert!(!r.to_string().contains("unrelated"), "{r}");
        assert!(!r.to_string().contains("separate"), "{r}");
        assert!(!r.to_string().contains("secret"));
        assert!(
            r["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|n| n["filePath"].is_string() && n["line"].is_number())
        );
        for edge in r["edges"].as_array().unwrap() {
            for k in ["from", "to"] {
                let idx = edge[k].as_u64().unwrap() as usize;
                assert_eq!(r["nodes"][idx]["id"], idx);
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn assignment_replaces_a_definite_value_and_keeps_conditional_alternatives() -> Result<()> {
    let tmp = sample()?;
    let e = open(tmp.path())?;
    let r = e
        .call(
            TOOL,
            json!({"symbolFqn":"d.Orders.replaced(int)"}),
            Default::default(),
        )
        .await?;
    assert!(has(&r, "kind", "write"), "{r}");
    assert!(has(&r, "kind", "literal"));
    assert!(!has(&r, "name", "previous"), "{r}");
    let u = e
        .call(
            TOOL,
            json!({"symbolFqn":"d.Orders.uncertain(int,boolean)"}),
            Default::default(),
        )
        .await?;
    assert!(has(&u, "name", "input"), "{u}");
    assert!(has(&u, "kind", "write"));
    assert!(
        u["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["conditional"] == true)
    );
    let pos = e
        .call(
            TOOL,
            json!({"filePath":"Orders.java","line":5,"column":30}),
            Default::default(),
        )
        .await?;
    assert_eq!(pos["nodes"][0]["kind"], "call", "{pos}");
    assert!(has(&pos, "name", "count"));
    Ok(())
}

#[tokio::test]
async fn kotlin_expression_bodies_and_unresolved_external_effects_are_explicit_and_bounded()
-> Result<()> {
    let temp = sample()?;
    fs::write(
        temp.path().join("Totals.kt"),
        r#"package d
class Totals {
    fun base(x: Int): Int = x + 3
    fun sum(start: Int): Int {
        val local = base(start)
        return local
    }
}
"#,
    )?;
    fs::write(
        temp.path().join("Client.java"),
        "package d; class Client { String load(String key) { return remote.fetch(key, \"neverEchoThis\"); } }",
    )?;
    let e = open(temp.path())?;
    let r = e
        .call(
            TOOL,
            json!({"symbolFqn":"d.Totals.sum(Int)"}),
            Default::default(),
        )
        .await?;
    for name in ["local", "x", "start"] {
        assert!(has(&r, "name", name), "{name} {r}");
    }
    let g = e
        .call(
            TOOL,
            json!({"symbolFqn":"d.Client.load(String)"}),
            Default::default(),
        )
        .await?;
    assert!(has(&g, "kind", "externalCall"), "{g}");
    assert!(!g.to_string().contains("neverEchoThis"));
    assert!(g["opaqueCalls"].as_u64().unwrap() > 0);
    let b = e
        .call(
            TOOL,
            json!({"symbolFqn":"d.Orders.total(int)","maxNodes":2}),
            Default::default(),
        )
        .await?;
    assert_eq!(b["truncated"], true);
    assert_eq!(b["nodes"].as_array().unwrap().len(), 2);
    for invalid in [
        json!({"symbolFqn":"Rates.twice"}),
        json!({"symbolFqn":"d.Orders.total(int)","parameter":"missing"}),
        json!({"filePath":"../x","line":1,"column":1}),
        json!({"symbolFqn":"d.Orders.total(int)","depth":500}),
    ] {
        assert!(e.call(TOOL, invalid, Default::default()).await.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn returned_object_depends_on_its_own_setter_write_with_real_body_evidence() -> Result<()> {
    let tmp = sample()?;
    fs::write(
        tmp.path().join("Box.java"),
        r#"package d;
class Box {
    int value;
    void setValue(int count){ this.value = count; }
    void setIgnored(int input){ System.out.println(input); }
}"#,
    )?;
    fs::write(
        tmp.path().join("Response.java"),
        r#"package d;
class Response {
    Box result(int expected, int other, int ignored) {
        Box a=new Box();
        Box b=new Box();
        a.setValue(expected);
        b.setValue(other);
        a.setIgnored(ignored);
        return a;
    }
}
"#,
    )?;
    let e = open(tmp.path())?;
    let r = e
        .call(
            TOOL,
            json!({"symbolFqn":"d.Response.result(int,int,int)"}),
            Default::default(),
        )
        .await?;
    assert!(has(&r, "name", "expected"), "{r}");
    assert!(!has(&r, "name", "other"), "{r}");
    assert!(!has(&r, "name", "ignored"), "{r}");
    assert!(
        r["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["kind"] == "receiverWrite" && x["line"] == 6)
    );
    Ok(())
}
