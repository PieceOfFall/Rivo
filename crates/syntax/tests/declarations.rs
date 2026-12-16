use rivo_core::Budget;
use rivo_syntax::{Kind, Lang, parse};

#[test]
fn java_structure_includes_nested_types_annotations_and_distinct_overloads() -> anyhow::Result<()> {
    let src = r#"package example.app;
import java.util.List;
import static java.util.Objects.requireNonNull;
@RestController
@RequestMapping("/pets")
public class Controller<T> extends Base<T> implements AutoCloseable {
    private final List<T> first=null, second=null;
    /** fetch by id */
    @GetMapping("/{id}")
    public T get(@PathVariable Integer id) { return first.get(id); }
    T get(String name) { String literal="int fake()"; return null; }
    record Pair<X>(String key, X value) {}
    Controller() {}
    void sum(int... xs) {}
    public void close(){}
}"#;
    let u = parse(Lang::Java, src, &Budget::seconds(5))?;
    assert!(u.diagnostics.is_empty(), "{:?}", u.diagnostics);
    assert_eq!(u.package, "example.app");
    assert_eq!(u.imports[0].path, "java.util.List");
    assert!(u.imports[1].is_static);
    let ids = u
        .symbols
        .iter()
        .enumerate()
        .map(|(i, _)| u.signature(i))
        .collect::<Vec<_>>();
    assert!(
        ids.contains(&"example.app.Controller.get(Integer)".to_string()),
        "{ids:?}"
    );
    assert!(ids.contains(&"example.app.Controller.get(String)".to_string()));
    assert!(ids.contains(&"example.app.Controller.Pair".to_string()));
    assert!(ids.contains(&"example.app.Controller.sum(int...)".to_string()));
    assert!(u.symbols.iter().all(|s| s.name != "fake"));
    let class = &u.symbols[0];
    assert_eq!(class.type_params, ["T"]);
    assert_eq!(class.parents, ["Base<T>", "AutoCloseable"]);
    assert_eq!(class.annotations[1].name, "RequestMapping");
    assert_eq!(class.annotations[1].args, "\"/pets\"");
    assert_eq!(
        u.symbols
            .iter()
            .filter(|s| s.kind == Kind::Field && s.ty == "List<T>")
            .count(),
        2
    );
    let get = u.symbols.iter().find(|s| s.name == "get").unwrap();
    assert_eq!(get.at.line, 10);
    assert_eq!(get.params[0].name, "id");
    assert_eq!(&src[get.at.range()], "get");
    assert_eq!(get.ty, "T");
    assert_eq!(
        u.symbols
            .iter()
            .filter(|s| s.kind == Kind::Constructor)
            .count(),
        1
    );
    Ok(())
}

#[test]
fn erroneous_input_still_provides_coordinates_and_valid_declarations() -> anyhow::Result<()> {
    let src = "class A {\n  int answer = ;\n  void ok(){}\n}";
    let u = parse(Lang::Java, src, &Budget::seconds(1))?;
    assert!(!u.diagnostics.is_empty());
    assert_eq!(u.diagnostics[0].at.line, 2);
    assert!(u.symbols.iter().any(|s| s.name == "ok"));
    assert!(parse(Lang::Java, src, &Budget::seconds(0)).is_err());
    Ok(())
}

#[test]
fn kotlin_constructor_properties_and_top_level_functions_share_the_model() -> anyhow::Result<()> {
    let src = r#"package dev.demo
import api.Pet as Animal
import java.util.*
@Service
class Shelter(private val pets: List<Animal>) : Store<Animal>, AutoCloseable {
    @GetMapping("/pet")
    fun pet(id: Int): Animal = pets[id]
    override fun close() {}
}
fun count(s: Shelter): Int = 1
"#;
    let u = parse(Lang::Kotlin, src, &Budget::seconds(1))?;
    assert_eq!(
        u.package,
        "dev.demo",
        "{}",
        rivo_syntax::syntax_tree(Lang::Kotlin, src, &Budget::seconds(1))?
            .root_node()
            .to_sexp()
    );
    assert_eq!(u.imports[0].alias.as_deref(), Some("Animal"));
    assert_eq!(u.imports[1].path, "java.util.*");
    assert_eq!(u.symbols[0].parents, ["Store<Animal>", "AutoCloseable"]);
    assert!(u.symbols[0].annotated("Service").is_some());
    assert!(
        u.symbols
            .iter()
            .any(|s| s.kind == Kind::Field && s.name == "pets" && s.ty == "List<Animal>")
    );
    let (id, fun) = u
        .symbols
        .iter()
        .enumerate()
        .find(|(_, s)| s.name == "pet")
        .unwrap();
    assert_eq!(u.signature(id), "dev.demo.Shelter.pet(Int)");
    assert_eq!(fun.ty, "Animal");
    assert_eq!(fun.annotations[0].args, "\"/pet\"");
    assert_eq!(u.signature(u.symbols.len() - 1), "dev.demo.count(Shelter)");
    Ok(())
}

#[test]
fn throws_clauses_follow_their_own_declaration_and_source_order() -> anyhow::Result<()> {
    let src = r#"class Api {
        Api() throws java.io.IOException {}
        void read() throws IllegalArgumentException, /* gap */ java.sql.SQLException {}
        void read(int n) {}
        <E extends Exception> void read(E e) throws E {throw e;}
    }"#;
    let unit = parse(Lang::Java, src, &Budget::seconds(2))?;
    let members = unit
        .symbols
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind.callable())
        .map(|(idx, _)| {
            unit.declared_exceptions(idx as u32)
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        members,
        [
            vec!["java.io.IOException"],
            vec!["IllegalArgumentException", "java.sql.SQLException"],
            vec![],
            vec!["E"]
        ]
    );
    Ok(())
}

#[test]
fn java8_enhanced_for_array_dimensions_follow_the_variable_name() -> anyhow::Result<()> {
    let src = "class Rows { void walk(String[][][] data) { for (String[] row[] : data) { System.out.println(row[0].length); } } }";
    let unit = parse(Lang::Java, src, &Budget::seconds(2))?;
    assert!(unit.diagnostics.is_empty());
    let symbol = unit.symbols.iter().find(|s| s.name == "row").unwrap();
    assert_eq!(symbol.kind, Kind::Local);
    assert_eq!(symbol.ty, "String[][]");
    Ok(())
}
