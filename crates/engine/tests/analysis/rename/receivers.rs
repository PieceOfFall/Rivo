//! Rewrite only the enclosing method and its actual references.
use super::*;

const SOURCE: &str = r#"public class Bag {
    private int score() { return 4; }
    class Reader {
        class Deeper { int test() { return score() + Bag.this.score(); } }
    }
    class Shadow {
        int score() { return 3; }
        int combine() { return score() + this.score() + Bag.this.score(); }
    }
    public static void main(String[] args) {
        Bag b = new Bag();
        System.out.println(b.new Reader().new Deeper().test() + b.new Shadow().combine());
    }
}
"#;

async fn run(e: &Arc<Engine>) -> Result<()> {
    let result = e
        .call(
            "execute_run_configuration",
            json!({"filePath":"Bag.java","line":10}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["output"], "18\n", "{result}");
    Ok(())
}

#[tokio::test]
async fn nested_classes_keep_their_own_methods_after_an_outer_rename() -> Result<()> {
    let (dir, e) = sample(&[("Bag.java", SOURCE)])?;
    run(&e).await?;
    let result = rename(&e,json!({"pathInProject":"Bag.java","symbolName":"score","contextSnippet":"private int score()","newName":"points"})).await?;
    assert_eq!(result["applied"], true, "{result}");
    let expected = SOURCE
        .replace("private int score()", "private int points()")
        .replace("Bag.this.score()", "Bag.this.points()")
        .replace("return score() + Bag.", "return points() + Bag.");
    assert_eq!(fs::read_to_string(dir.path().join("Bag.java"))?, expected);
    run(&e).await
}
