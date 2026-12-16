//! Anonymous classes may override one contract while hiding an unrelated
//! method of the enclosing class. Check the transformed Java program itself.
use super::*;

const QUEUE: &str = r#"public class Queue {
    interface Task<T> { int accept(T value); }
    static int accept(Integer n) { return n + 100; }
    int bonus(int n) { return n * 2; }
    int total(final int start) {
        Task<Integer> a = new Task<Integer>() {
            public int accept(Integer n) { return bonus(n) + start; }
        };
        int b = new Task<Integer>() {
            public int accept(Integer n) { return n + 1; }
            int onlyHere() { return this.accept(3); }
        }.onlyHere();
        return a.accept(1) + b + accept(2);
    }
    public static void main(String[] args) {
        System.out.println(new Queue().total(10));
    }
}
"#;

async fn run(e: &Arc<Engine>) -> Result<()> {
    let result = e
        .call(
            "execute_run_configuration",
            json!({"filePath":"Queue.java","line":15}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["output"], "118\n", "{result}");
    Ok(())
}

#[tokio::test]
async fn contract_changes_reach_anonymous_implementations_and_keep_unrelated_outer_names()
-> Result<()> {
    let (root, e) = sample(&[("Queue.java", QUEUE)])?;
    run(&e).await?;
    let mut request = json!({"pathInProject":"Queue.java","symbolName":"accept",
        "contextSnippet":"int accept(T value)","newName":"apply","preview":true});
    let preview = rename(&e, request.clone()).await?;
    assert_eq!(preview["ok"], true, "{preview}");
    assert_eq!(fs::read_to_string(root.path().join("Queue.java"))?, QUEUE);
    request["preview"] = json!(false);
    let result = rename(&e, request).await?;
    assert_eq!(result["applied"], true, "{result}");
    let expected = QUEUE
        .replace("accept(", "apply(")
        .replace("static int apply(", "static int accept(")
        .replace(" + apply(2)", " + accept(2)");
    assert_eq!(
        fs::read_to_string(root.path().join("Queue.java"))?,
        expected
    );
    run(&e).await?;
    Ok(())
}

#[tokio::test]
async fn a_captured_value_and_an_outer_instance_method_resolve_past_anonymous_this() -> Result<()> {
    let (root, e) = sample(&[("Queue.java", QUEUE)])?;
    let mut expected = QUEUE.to_owned();
    for (from, to) in [
        ("bonus", "doubleIt"),
        ("start", "offset"),
        ("onlyHere", "runTask"),
    ] {
        let result = rename(
            &e,
            json!({"pathInProject":"Queue.java","symbolName":from,"newName":to}),
        )
        .await?;
        assert_eq!(result["applied"], true, "{result}");
        expected = expected.replace(from, to);
        assert_eq!(
            fs::read_to_string(root.path().join("Queue.java"))?,
            expected,
            "{from}"
        );
    }
    run(&e).await?;
    Ok(())
}
