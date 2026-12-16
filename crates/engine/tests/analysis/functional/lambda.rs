use super::*;
const NAMES: &str = r#"package sample;

import java.util.function.*;
import java.util.List;

class Item {
    String label() { return "original"; }
}
class Scope {
    Item item;
    Function<Item, String> renderer = item -> item.label();
    void run(List<Item> items) {
        items.forEach(item -> System.out.println(item.label()));
        items.forEach((Item item) -> System.out.println(item.label()));
        BiFunction<Item, Item, String> combine = (item, other) -> item.label() + other.label();
        System.out.println(item.label());
    }
}
"#;

#[tokio::test]
async fn same_named_fields_and_each_java8_lambda_are_independently_renameable() -> Result<()> {
    for enhanced in [true, false] {
        let (dir, e) = fixture(NAMES, enhanced)?;
        let mut expected = NAMES.to_owned();
        for (snippet, new, line) in [
            ("Item item;", "saved", 10),
            ("renderer = item ->", "rendered", 11),
            ("items.forEach(item ->", "first", 13),
            ("(Item item) ->", "second", 14),
            ("(item, other) ->", "key", 15),
        ] {
            let out = change(&e, "item", new, snippet).await?;
            assert_eq!(out["applied"], true, "{snippet} {out}");
            assert_eq!(out["affects"]["usages"], 1, "{snippet} {out}");
            expected = expected
                .lines()
                .enumerate()
                .map(|(i, s)| {
                    if i + 1 == line || (line == 10 && i + 1 == 16) {
                        s.replace("item", new)
                            .replace(&format!("{new}s.forEach"), "items.forEach")
                    } else {
                        s.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            assert_eq!(fs::read_to_string(dir.path().join("Scope.java"))?, expected);
        }
    }
    Ok(())
}

#[tokio::test]
async fn infer_function_bifunction_and_iterable_input_types_without_field_fallback() -> Result<()> {
    let (dir, e) = fixture(NAMES, true)?;
    assert_eq!(usage_lines(&e, "sample.Scope.item").await?, [16]);
    assert_eq!(
        usage_lines(&e, "sample.Item.label()").await?,
        [11, 13, 14, 15, 15, 16]
    );
    let result = change(&e, "label", "show", "String label()").await?;
    assert_eq!(result["affects"]["usages"], 6, "{result}");
    assert_eq!(
        fs::read_to_string(dir.path().join("Scope.java"))?,
        NAMES.replace("label()", "show()")
    );
    Ok(())
}

#[tokio::test]
async fn nested_streams_maps_optional_and_custom_sam_calls_retain_receiver_types() -> Result<()> {
    let source = r#"package demo;
import java.util.*;
import java.util.function.*;
class Note { String title() { return "yes"; } }
class User { Note first() { return new Note(); } }
interface View<T> { String show(T t); default int size() {return 1;} }
interface NoteView extends View<Note> {}
class Scope {
    static <T> void render(T input, View<T> view) {}
    void run(List<User> users, Map<User, Note> pairs, Optional<Note> maybe) {
        users.stream().filter(u -> u.first()!=null).forEach(u -> System.out.print(u.first().title()));
        users.stream().map(person -> person.first()).peek(n -> n.title()).filter(n -> !n.title().isEmpty()).count();
        pairs.forEach((user,note) -> System.out.println(user.first().title() + note.title()));
        pairs.computeIfAbsent(users.get(0), key -> key.first()).title();
        maybe.ifPresent(value -> System.out.println(value.title()));
        NoteView v = note -> note.title();
        render(new Note(), n -> n.title());
        Function<User,Function<Note,String>> two = a -> b -> a.first().title() + b.title();
        users.forEach(u -> maybe.ifPresent(n -> System.out.println(n.title() + u.first().title())));
    }
}
"#;
    let (_dir, e) = fixture(source, true)?;
    assert_eq!(
        usage_lines(&e, "demo.User.first()").await?,
        [11, 11, 12, 13, 14, 18, 19]
    );
    assert_eq!(
        usage_lines(&e, "demo.Note.title()").await?,
        [11, 12, 12, 13, 13, 14, 15, 16, 17, 18, 18, 19, 19]
    );
    Ok(())
}

#[tokio::test]
async fn typed_untyped_and_unknown_lambda_parameters_all_shadow_the_outer_field() -> Result<()> {
    let code = r#"class Item { int size() { return 1; } }
class Scope {
    Item x;
    void run(Unknown api) {
        api.with(x -> x.size());
        api.with((int x) -> x + 1);
        api.with((Item x) -> x.size());
        api.with((x, y) -> { return x.size() + y.size(); });
        x.size();
    }
}
"#;
    let (_d, e) = fixture(code, true)?;
    assert_eq!(usage_lines(&e, "Scope.x").await?, [9]);
    assert_eq!(usage_lines(&e, "Item.size()").await?, [7, 9]);
    let out = change(&e, "x", "y", "(x, y) ->").await?;
    assert_eq!(out["error"]["kind"], "conflicts_found", "{out}");
    Ok(())
}

#[tokio::test]
async fn loaded_jdk_declarations_keep_the_same_lambda_call_targets_as_project_search() -> Result<()>
{
    let src = include_str!("../../../../../tests/fixtures/lambda/Entry.java");
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Entry.java"), src)?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let graph=e.call("analyze_calls",json!({"symbolFqn":"sample.Entry.run","analysisKind":"OUTGOING_CALLS","maxChildren":80,"depth":1}),Default::default()).await?;
    let tree = graph.as_str().unwrap();
    // The field initializer is outside run and contributes one call of each.
    assert!(tree.contains("first() [8 usages"), "{tree}");
    assert!(tree.contains("title() [13 usages"), "{tree}");
    assert!(tree.contains("sample.Note.title(String)"), "{tree}");
    Ok(())
}
