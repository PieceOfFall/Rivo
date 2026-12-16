//! An inherited nested type has its declaring owner's identity even if
//! the child writes its name unqualified and inherits through a generic base.
use super::*;

const JAVA: &str = r#"package graph;
interface Channel<T> {
    interface Visitor<A> { int read(A value); }
    int submit(Visitor<T> visitor);
}
abstract class Stage<P> implements Channel<P> {}
class Other {
    interface Visitor<T> { int read(T value); }
}
class Queue extends Stage<Integer> {
    public int submit(Visitor<Integer> visit) { return visit.read(3); }
    public int submit(Other.Visitor<Integer> visit) { return visit.read(99); }
}
class Shadow extends Stage<Integer> {
    interface Visitor<T> { int read(T value); }
    public int submit(Channel.Visitor<Integer> value) { return value.read(7); }
    public int submit(Visitor<Integer> value) { return 100; }
}
public class Pipeline {
    public static void main(String[] args) {
        Queue q = new Queue();
        Channel.Visitor<Integer> reader = n -> n;
        Other.Visitor<Integer> other = n -> n;
        Channel<Integer> second = new Shadow();
        System.out.println(q.submit(reader) + q.submit(other) + second.submit(reader));
    }
}
"#;

async fn execute(e: &Arc<Engine>) -> Result<()> {
    let result = e
        .call(
            "execute_run_configuration",
            json!({"filePath":"graph/Pipeline.java","line":20}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["output"], "109\n", "{result}");
    Ok(())
}

#[tokio::test]
async fn inherited_member_types_connect_the_right_overrides_and_overloads() -> Result<()> {
    let (root, e) = sample(&[("graph/Pipeline.java", JAVA)])?;
    execute(&e).await?;
    let result = rename(
        &e,
        json!({"pathInProject":"graph/Pipeline.java","symbolName":"submit",
        "contextSnippet":"int submit(Visitor<T> visitor)","newName":"send"}),
    )
    .await?;
    assert_eq!(result["ok"], true, "{result}");
    let after = fs::read_to_string(root.path().join("graph/Pipeline.java"))?;
    let expected = JAVA
        .replace("submit(Visitor<T> visitor)", "send(Visitor<T> visitor)")
        .replace(
            "submit(Visitor<Integer> visit)",
            "send(Visitor<Integer> visit)",
        )
        .replace(
            "submit(Channel.Visitor<Integer> value)",
            "send(Channel.Visitor<Integer> value)",
        )
        .replace("submit(reader)", "send(reader)");
    assert_eq!(after, expected);
    execute(&e).await?;
    Ok(())
}

#[tokio::test]
async fn nested_type_rename_keeps_unrelated_and_shadowing_declarations() -> Result<()> {
    let (root, e) = sample(&[("graph/Pipeline.java", JAVA)])?;
    let result = rename(
        &e,
        json!({"pathInProject":"graph/Pipeline.java","symbolName":"Visitor",
        "contextSnippet":"interface Visitor<A>","newName":"Reader"}),
    )
    .await?;
    assert_eq!(result["ok"], true, "{result}");
    let after = fs::read_to_string(root.path().join("graph/Pipeline.java"))?;
    let expected = JAVA
        .replace("Visitor<A>", "Reader<A>")
        .replace("Channel.Visitor", "Channel.Reader")
        .replace("submit(Visitor<T> visitor)", "submit(Reader<T> visitor)")
        .replace(
            "submit(Visitor<Integer> visit)",
            "submit(Reader<Integer> visit)",
        );
    assert_eq!(after, expected);
    execute(&e).await?;
    Ok(())
}

#[tokio::test]
async fn inherited_names_shadow_imports_and_respect_every_package_boundary() -> Result<()> {
    let (_root, e) = sample(&[
        (
            "lib/Parent.java",
            "package lib; public class Parent { protected static class Key {} private static class Secret {} static class Local {} }",
        ),
        (
            "app/Child.java",
            "package app; import foreign.Key; import foreign.Secret; public class Child extends lib.Parent { Key k; Secret s; }",
        ),
        (
            "lib/Back.java",
            "package lib; class Back extends app.Child { Local l; Key k; } class Local {}",
        ),
        ("foreign/Key.java", "package foreign; public class Key {}"),
        (
            "foreign/Secret.java",
            "package foreign; public class Secret {}",
        ),
        (
            "Port.java",
            "interface Root { interface Token {} } interface Left extends Root {} interface Right extends Root {} class Port implements Left, Right { Token first; } class Token {}",
        ),
    ])?;
    for (name, count) in [
        ("lib.Parent.Key", 2),
        ("lib.Parent.Secret", 0),
        ("foreign.Secret", 1),
        ("lib.Parent.Local", 0),
        ("lib.Local", 1),
        ("Root.Token", 1),
    ] {
        let query = json!({"symbolFqn":name});
        let out = e.call("find_usages", query, Default::default()).await?;
        assert_eq!(out["total"], count, "{name}: {out}");
    }
    Ok(())
}

#[tokio::test]
async fn ambiguous_member_types_are_reported_and_never_renamed_by_guessing() -> Result<()> {
    let java = "package collision; interface Left { interface Key {} } interface Right { interface Key {} } class Mapper implements Left, Right { Key broken; } class Key {}";
    let (root, e) = sample(&[("collision/Mapper.java", java)])?;
    for owner in ["Left", "Right"] {
        let usages = e
            .call(
                "find_usages",
                json!({"symbolFqn":format!("collision.{owner}.Key")}),
                Default::default(),
            )
            .await?;
        assert_eq!(usages["ambiguous"], 1, "{usages}");
        assert_eq!(usages["total"], 0, "{usages}");
        let result = rename(
            &e,
            json!({"pathInProject":"collision/Mapper.java","symbolName":"Key",
            "contextSnippet":format!("interface {owner} {{ interface Key"),"newName":"OtherKey"}),
        )
        .await?;
        assert_eq!(result["ok"], false, "{result}");
        assert_eq!(
            fs::read_to_string(root.path().join("collision/Mapper.java"))?,
            java
        );
    }
    let sibling = e
        .call(
            "find_usages",
            json!({"symbolFqn":"collision.Key"}),
            Default::default(),
        )
        .await?;
    assert_eq!(sibling["total"], 0, "{sibling}");
    Ok(())
}

#[tokio::test]
async fn a_member_type_qualified_by_an_inheriting_class_still_belongs_to_the_base() -> Result<()> {
    let java = "package chain; class Base { static class Ticket {} } class Sub extends Base {} class Use { Sub.Ticket a; chain.Sub.Ticket b; }";
    let (root, e) = sample(&[("chain/Use.java", java)])?;
    let result = rename(
        &e,
        json!({"pathInProject":"chain/Use.java","symbolName":"Ticket","newName":"Pass"}),
    )
    .await?;
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        fs::read_to_string(root.path().join("chain/Use.java"))?,
        java.replace("Ticket", "Pass")
    );
    Ok(())
}

#[tokio::test]
async fn inherited_type_constructors_class_literals_and_member_qualifiers_keep_their_owner()
-> Result<()> {
    let base = "package other; public class Base { public static class Token { public Token() {} public static final int ID = 1; public static class View {} } }";
    let child = "package other; public class Sub extends Base {}";
    let file = r#"package user;
import other.Sub;
public class Client extends Sub {
    Token local = new Token();
    Sub.Token imported = new Sub.Token();
    other.Sub.Token full = new other.Sub.Token();
    Class<?> cls = Sub.Token.class;
    int id = Sub.Token.ID + Token.ID;
    Sub.Token.View view = new Sub.Token.View();
    other.Sub.Token.View next = view;
}
"#;
    for (target, snippet, auto) in [
        ("Token", "class Token", true),
        ("View", "class View", true),
        ("View", "class View", false),
        ("ID", "int ID", true),
    ] {
        let (root, e) = sample(&[
            ("other/Base.java", base),
            ("other/Sub.java", child),
            ("user/Client.java", file),
        ])?;
        let result = rename(
            &e,
            json!({
                "pathInProject":"other/Base.java","symbolName":target,"contextSnippet":snippet,
                "newName":"Label","applyAutomaticRenamers":auto
            }),
        )
        .await?;
        assert_eq!(result["ok"], true, "{result}");
        for (name, source) in [
            ("other/Base.java", base),
            ("other/Sub.java", child),
            ("user/Client.java", file),
        ] {
            let mut expected = source.replace(target, "Label");
            if auto && target == "View" {
                expected = expected.replace("view", "label");
            }
            assert_eq!(
                fs::read_to_string(root.path().join(name))?,
                expected,
                "{name} for {target}, auto={auto}"
            );
        }
    }
    Ok(())
}
