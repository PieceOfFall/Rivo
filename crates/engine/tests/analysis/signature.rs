use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

fn fixture(files: &[(&str, &str)]) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    for &(path, source) in files {
        fs::write(root.path().join(path), source)?;
    }
    let engine = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    Ok((root, engine))
}

async fn preview(engine: &Arc<Engine>, request: &Value) -> Result<Value> {
    engine
        .call(
            "preview_change_signature",
            request.clone(),
            Default::default(),
        )
        .await
}

async fn apply(engine: &Arc<Engine>, request: &Value, plan: &Value) -> Result<Value> {
    let mut args = request.clone();
    args["planId"] = plan["planId"].clone();
    engine
        .call("change_signature", args, Default::default())
        .await
}

#[tokio::test]
async fn evolves_interface_implementations_and_only_the_correct_calls() -> Result<()> {
    let api = "interface Api { String label(final String name, int id, int unused); }";
    let service = "class Labels implements Api { @Override public String label(String text, int key, int unused){ return text + key; } String label(int id){ return \"label\"; } }";
    let user = "class User {\r\n String run(Api a, Labels b){return a.label(\"😀,a\", 12, 0) + b.label(\"x\", 7, 0) + b.label(1);}\r\n}";
    let (root, e) = fixture(&[
        ("Api.java", api),
        ("Labels.java", service),
        ("User.java", user),
    ])?;
    let req = json!({"symbolFqn":"Api.label(String,int,int)","parameters":[
        {"from":2},{"from":1},{"name":"show","type":"boolean","defaultValue":true}]});
    let plan = preview(&e, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    assert_eq!(plan["applied"], false);
    assert_eq!(
        plan["affects"],
        json!({"files":3,"declarations":2,"usages":2})
    );
    assert_eq!(plan["planId"].as_str().unwrap().len(), 64);
    assert!(
        plan["diff"]
            .as_str()
            .unwrap()
            .contains("label(int id, final String name, boolean show)")
    );
    let read = |p: &str| fs::read_to_string(root.path().join(p)).unwrap();
    assert_eq!(read("Api.java"), api);
    assert_eq!(read("User.java"), user);
    assert_eq!(read("Labels.java"), service);
    let result = apply(&e, &req, &plan).await?;
    assert_eq!(result["applied"], true, "{result}");
    assert_eq!(
        read("Labels.java"),
        service.replace(
            "String text, int key, int unused",
            "int key, String text, boolean show"
        )
    );
    assert_eq!(
        read("User.java"),
        user.replace("\"😀,a\", 12, 0", "12, \"😀,a\", true")
            .replace("\"x\", 7, 0", "7, \"x\", true")
    );
    let report = e
        .call(
            "find_usages",
            json!({"symbolFqn":"Api.label(int,String,boolean)"}),
            Default::default(),
        )
        .await?;
    assert_eq!(report["total"], 1, "{report}");
    Ok(())
}

#[tokio::test]
async fn refuses_stale_preview_and_plan_substitution_without_writes() -> Result<()> {
    let source = "class A { static void f(int n){} void run(){ f(7); } }";
    let (dir, e) = fixture(&[("A.java", source)])?;
    let req = json!({"symbolFqn":"A.f(int)","parameters":[{"from":1},{"type":"long","name":"epoch","defaultValue":12}]});
    let plan = preview(&e, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    let mut changed = req.clone();
    changed["parameters"][1]["defaultValue"] = 42.into();
    assert_eq!(
        apply(&e, &changed, &plan).await?["error"]["kind"],
        "stale_plan"
    );
    fs::write(
        dir.path().join("B.java"),
        "class B {void run(){ A.f(42); }}",
    )?;
    let stale = apply(&e, &req, &plan).await?;
    assert_eq!(stale["error"]["kind"], "stale_plan", "{stale}");
    assert_eq!(fs::read_to_string(dir.path().join("A.java"))?, source);
    let fresh = preview(&e, &req).await?;
    assert_eq!(fresh["affects"]["usages"], 2, "{fresh}");
    assert_eq!(apply(&e, &req, &fresh).await?["applied"], true);
    assert!(fs::read_to_string(dir.path().join("B.java"))?.contains("A.f(42, 12L)"));
    Ok(())
}

#[tokio::test]
async fn rejects_side_effects_capture_overloads_and_unsafe_references() -> Result<()> {
    let swap = json!([{"from":2},{"from":1}]);
    let remove = json!([{"from":1}]);
    let add = json!([{"from":1},{"from":2},{"name":"event","type":"int","defaultValue":8}]);
    for (members, params, kind) in [
        (
            "void f(int n, int k){} void g(int v){ f(v++, v); }",
            &swap,
            "argument_evaluation",
        ),
        (
            "void f(int n, int k){} int call(){return 0;} void g(){f(1,call());}",
            &remove,
            "argument_evaluation",
        ),
        ("int f(int n, int k){return k;}", &remove, "used_parameter"),
        (
            "void f(int n, int k){} void f(int n){}",
            &remove,
            "signature_collision",
        ),
        (
            "void f(int n,int k){} java.util.function.BiConsumer<Integer,Integer> c=this::f;",
            &swap,
            "method_reference",
        ),
        (
            "int event; int f(int n,int k){return event;}",
            &add,
            "name_capture",
        ),
        ("void f(int n,int k){ int event=0; }", &add, "name_capture"),
        (
            "void f(int n,int k){}",
            &json!([{"from":1},{"from":1}]),
            "invalid_parameters",
        ),
    ] {
        let source = format!("class A {{ {members} }}");
        let (dir, e) = fixture(&[("A.java", &source)])?;
        let req = json!({"symbolFqn":"A.f(int,int)","parameters":params});
        let plan = preview(&e, &req).await?;
        assert_eq!(plan["error"]["kind"], kind, "{members}: {plan}");
        assert_eq!(plan["applied"], false);
        assert!(plan.get("planId").is_none());
        assert_eq!(fs::read_to_string(dir.path().join("A.java"))?, source);
    }
    Ok(())
}

#[tokio::test]
async fn preserves_argument_comments_and_nested_invocations_with_java_literals() -> Result<()> {
    let source = r#"class A {
    static String wrap(String value){return value;}
    String run(){return wrap(/* outer */ wrap("inner"));}
}"#;
    let (dir, e) = fixture(&[("A.java", source)])?;
    let req = json!({"symbolFqn":"A.wrap(String)","parameters":[{"name":"tag","type":"String","defaultValue":"a\n\"中\\u000a"},{"from":1}]});
    let plan = preview(&e, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    let applied = apply(&e, &req, &plan).await?;
    assert_eq!(applied["applied"], true, "{applied}");
    let after = fs::read_to_string(dir.path().join("A.java"))?;
    assert!(
        after.contains(r#"wrap("a\n\"中\\u000a", /* outer */ wrap("a\n\"中\\u000a", "inner"))"#),
        "{after}"
    );
    Ok(())
}

#[tokio::test]
async fn refuses_implicit_implementations_and_checks_external_contracts() -> Result<()> {
    let req = json!({"symbolFqn":"Callback.consume(String)","parameters":[{"from":1},{"name":"count","type":"int","defaultValue":1}]});
    let callback = "interface Callback { void consume(String input); }";
    for (site, kind) in [
        (
            "class Use { Callback cb = x -> {}; }",
            "implicit_implementation",
        ),
        (
            "class Use { Callback cb = System.out::println; }",
            "implicit_implementation",
        ),
        (
            "class Use { Callback cb = new Callback() { public void consume(String x) {} }; }",
            "implicit_implementation",
        ),
        (
            "class Use { static void register(Callback c){} void run(){register(x -> {});} }",
            "implicit_implementation",
        ),
    ] {
        let (_root, engine) = fixture(&[("Callback.java", callback), ("Use.java", site)])?;
        let result = preview(&engine, &req).await?;
        assert_eq!(result["error"]["kind"], kind, "{site}: {result}");
    }
    let (_root, engine) = fixture(&[
        ("Callback.java", callback),
        (
            "Mapper.xml",
            r#"<mapper namespace="Callback"><select id="consume">select 1</select></mapper>"#,
        ),
    ])?;
    assert_eq!(
        preview(&engine, &req).await?["error"]["kind"],
        "mapper_contract"
    );
    Ok(())
}

#[tokio::test]
async fn readonly_preview_and_explicit_write_permission_are_separate() -> Result<()> {
    let (root, _) = fixture(&[("A.java", "class A { void f(){} void g(){ f(); } }")])?;
    let read = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let req = json!({"symbolFqn":"A.f()","parameters":[{"type":"String","name":"key","defaultValue":"value"}]});
    let plan = preview(&read, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    assert!(apply(&read, &req, &plan).await.is_err());
    let strict = Engine::new(&[root.path().to_owned()], Default::default())?;
    assert!(preview(&strict, &req).await.is_err());
    for parameter in [
        json!({"name":"bad","type":"Integer","defaultValue":1}),
        json!({"name":"x","type":"int","defaultValue":2147483648_i64}),
        json!({"name":"throw","type":"int","defaultValue":7}),
        json!({"name":"flag","type":"boolean","defaultValue":"false"}),
    ] {
        let bad = json!({"symbolFqn":"A.f()","parameters":[parameter]});
        assert_eq!(
            preview(&read, &bad).await?["error"]["kind"],
            "invalid_parameters"
        );
    }
    assert_eq!(
        fs::read_to_string(root.path().join("A.java"))?,
        "class A { void f(){} void g(){ f(); } }"
    );
    Ok(())
}

#[tokio::test]
async fn positional_kotlin_calls_follow_java_and_escape_interpolation() -> Result<()> {
    let java =
        "package demo; public class A { public String combine(String s,int i){ return s+i; } }";
    let kt = "package demo\nfun render(a: A, n: Int) = a.combine(\"hi\", n)\n";
    let (dir, e) = fixture(&[("A.java", java), ("Use.kt", kt)])?;
    let req = json!({"symbolFqn":"demo.A.combine(String,int)","parameters":[{"from":2},{"from":1},{"name":"tag","type":"String","defaultValue":"$config\n"}]});
    let plan = preview(&e, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    assert_eq!(plan["affects"]["usages"], 1);
    let result = apply(&e, &req, &plan).await?;
    assert_eq!(result["applied"], true, "{result}");
    let text = fs::read_to_string(dir.path().join("Use.kt"))?;
    assert!(
        text.contains(r#"a.combine(n, "hi", "\$config\n")"#),
        "{text}"
    );
    Ok(())
}

#[tokio::test]
async fn protects_kotlin_references_and_invisible_trailing_arguments() -> Result<()> {
    for (method, signature, caller, kind) in [
        (
            "public int value(int n){return n;}",
            "value(int)",
            "fun ref(a: A) = a::value",
            "method_reference",
        ),
        (
            "public void visit(String s, Runnable task){}",
            "visit(String,Runnable)",
            "fun visit(a: A) { a.visit(\"ok\") { println(\"done\") } }",
            "unsupported_caller",
        ),
    ] {
        let java = format!("package demo; public class A {{ {method} }}");
        let kt = format!("package demo\n{caller}\n");
        let (dir, e) = fixture(&[("A.java", &java), ("Use.kt", &kt)])?;
        let req = json!({"symbolFqn":format!("demo.A.{signature}"),"parameters":[{"from":1},{"name":"debug","type":"boolean","defaultValue":false}]});
        let result = preview(&e, &req).await?;
        assert_eq!(result["error"]["kind"], kind, "{caller}: {result}");
        assert_eq!(fs::read_to_string(dir.path().join("Use.kt"))?, kt);
    }
    Ok(())
}

#[tokio::test]
async fn javadoc_param_blocks_follow_their_own_declaration() -> Result<()> {
    let text = "class A {\r\n    /**\r\n     * More.\r\n     * @param <T> value type\r\n     * @param text hello\r\n     *   world\r\n     * @param key id\r\n     * @param dropped obsolete\r\n     * @return joined\r\n     */\r\n    static <T> String join(String text, int key, T dropped) {return text + key;}\r\n}\r\n";
    let (dir, e) = fixture(&[("A.java", text)])?;
    let req = json!({"symbolFqn":"A.join(String,int,T)","parameters":[{"from":2},{"from":1}]});
    let plan = preview(&e, &req).await?;
    assert_eq!(plan["ok"], true, "{plan}");
    assert_eq!(apply(&e, &req, &plan).await?["applied"], true);
    let expected = text
        .replace(
            "     * @param key id\r\n     * @param dropped obsolete\r\n",
            "",
        )
        .replace(
            "     * @param text",
            "     * @param key id\r\n     * @param text",
        )
        .replace("String text, int key, T dropped", "int key, String text");
    assert_eq!(fs::read_to_string(dir.path().join("A.java"))?, expected);
    Ok(())
}
