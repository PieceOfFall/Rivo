//! Container diagnostics follow Java SE overloads, local flow and escape boundaries.
use super::{Engine, Result, Value, findings, fs, workspace};
use std::sync::Arc;

const EMPTY: &str = "RedundantOperationOnEmptyContainer";

async fn matching(engine: &Arc<Engine>, name: &str, rule: &str) -> Result<Vec<Value>> {
    Ok(findings(engine, name, "warning")
        .await?
        .into_iter()
        .filter(|row| row["inspectionId"] == rule)
        .collect())
}

#[tokio::test]
async fn only_empty_platform_objects_and_applicable_overloads_are_reported() -> Result<()> {
    let body = r#"package tester;
import java.util.*;
public class Bins {
    public static void main(String[] args) {
        new ArrayList<String>(args.length).clear();
        (new java.util.ArrayList<String>()).remove(0);
        new HashMap<String, String>(2, 0.5f).replace("a","b");
        System.out.println(Collections.emptyMap().get("x"));
        new ArrayList<>(Arrays.asList(args)).clear();
        new TreeMap<String,String>(String.CASE_INSENSITIVE_ORDER).get("x");
        new HashMap<String,String>(Collections.singletonMap("k","v")).remove("k");
        new ArrayList<String>() {{ add("x"); }}.clear();
        new Other.ArrayList<String>().clear();
        new ArrayList<String>().contains("x");
        new ArrayList<String>().get(0);
        new HashMap<String, String>().put("x", "y");
        //noinspection RedundantOperationOnEmptyContainer
        new ArrayList<String>().remove("x");
    }
}
class Other {
    static class ArrayList<T> extends java.util.ArrayList<T> {}
}"#;
    let (root, engine) = workspace(&[("Bins.java", body)])?;
    let rows = matching(&engine, "Bins", EMPTY).await?;
    assert_eq!(rows.len(), 4, "{rows:?}");
    for (row, (line, column, receiver)) in rows.iter().zip([
        (5, 9, "Collection 'new ArrayList<String>(args.length)'"),
        (6, 10, "Collection 'new java.util.ArrayList<String>()'"),
        (7, 9, "Map 'new HashMap<String, String>(2, 0.5f)'"),
        (8, 28, "Map 'Collections.emptyMap()'"),
    ]) {
        assert_eq!(row["line"], line);
        assert_eq!(row["column"], column);
        assert_eq!(row["severity"], "WARNING");
        assert_eq!(row["description"], format!("{receiver} is always empty"));
    }
    let dir = root.path().join(".idea/inspectionProfiles");
    fs::create_dir_all(&dir)?;
    fs::write(
        dir.join("Project_Default.xml"),
        format!(r#"<profile><inspection_tool class="{EMPTY}" enabled="false"/></profile>"#),
    )?;
    assert!(matching(&engine, "Bins", EMPTY).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn locals_follow_ordered_operations_without_crossing_escapes_or_back_edges() -> Result<()> {
    let body = r#"package tester;
import java.util.*;
public class Items {
    static void fill(List<String> a) { a.add("x"); }
    static void test(boolean flag, String[] args) {
        List<String> a = new ArrayList<>();
        if (flag) a.clear();
        a.remove("x");
        if (flag) a.add("value");
        a.clear();
        a.forEach(System.out::print);
        fill(a);
        a.clear();
        List<String> b = new ArrayList<>();
        List<String> alias = b;
        alias.add("x");
        b.clear();
        Map<String, String> m = new HashMap<>();
        for (String item : args) {
            m.get(item);
            m.put(item, item);
            List<String> inner = new ArrayList<>();
            inner.remove(item);
            inner.add(item);
        }
        m.clear();
        m.remove("x");
        List<String> c = new ArrayList<>();
        c = Arrays.asList(args);
        c.remove("x");
        List<String> d = new LinkedList<>();
        Runnable later = () -> d.clear();
        d.add("x");
        later.run();
        List<String> e = new ArrayList<>();
        e.remove(e.add("x"));
    }
}"#;
    let (_root, engine) = workspace(&[("Items.java", body)])?;
    let rows = matching(&engine, "Items", EMPTY).await?;
    let actual: Vec<_> = rows
        .iter()
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        actual,
        [
            (7, "Collection 'a' is always empty"),
            (8, "Collection 'a' is always empty"),
            (11, "Collection 'a' is always empty"),
            (23, "Collection 'inner' is always empty"),
            (27, "Map 'm' is always empty"),
        ],
        "{rows:?}"
    );
    Ok(())
}

const USAGE: &str = "MismatchedCollectionQueryUpdate";

#[tokio::test]
async fn declaration_diagnostics_distinguish_reads_writes_and_escaped_contents() -> Result<()> {
    let body = r#"package tester;
import java.util.*;
public class Balance {
    static void publish(List<String> x) { System.out.println(x); }
    static void test(String[] inputs) {
        List<String> removed = new ArrayList<>();
        removed.clear();
        Map<String,String> store = new HashMap<>();
        for (String s : inputs) store.put(s, "x");
        List<String> log = new LinkedList<>();
        log.forEach(System.out::print);
        Set<String> both = new HashSet<>();
        both.add("x");
        System.out.println(both.size());
        List<String> external = new ArrayList<>();
        external.add("x");
        publish(external);
        List<String> discarded = new ArrayList<>();
        discarded.size();
        Map<String,String> query = new HashMap<>();
        System.out.println(query.containsKey("x"));
        List<String> alias = new ArrayList<>();
        List<String> target = alias;
        target.add("x");
        //noinspection MismatchedCollectionQueryUpdate
        List<String> ignored = new ArrayList<>();
        ignored.clear();
    }
}"#;
    let (_root, engine) = workspace(&[("Balance.java", body)])?;
    let rows = matching(&engine, "Balance", USAGE).await?;
    let actual: Vec<_> = rows
        .iter()
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["column"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        actual,
        [
            (
                6,
                22,
                "Update operations on empty collection 'removed' have no effect"
            ),
            (
                8,
                28,
                "Contents of collection 'store' are updated, but never queried"
            ),
            (
                10,
                22,
                "Contents of empty collection 'log' are queried, but it's never populated"
            ),
            (
                20,
                28,
                "Contents of empty collection 'query' are queried, but it's never populated"
            ),
            (
                22,
                22,
                "Contents of collection 'alias' are updated, but never queried"
            ),
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn map_views_mutate_the_map_and_fresh_assignments_detach_old_aliases() -> Result<()> {
    let body = r#"package tester;
import java.util.*;
public class Views {
    public static void main(String[] args) {
        Map<String,String> m = new HashMap<>();
        m.values().clear();
        m.put("k","v");
        m.keySet().clear();
        for (String key : m.keySet()) System.out.println(key);
        List<String> x = new ArrayList<>(Arrays.asList(args));
        x.clear();
        x.remove("x");
        List<String> y = new ArrayList<>();
        y.add("a");
        y = new ArrayList<>();
        y.remove("a");
        Queue<String> q = new ArrayDeque<>();
        q.remove();
        List<String> a = new ArrayList<>();
        List<String> alias = a;
        a.add("x");
        a = new ArrayList<>();
        alias.clear();
        List<String> b = new ArrayList<>();
        System.out.println(b);
        b.clear();
    }
}"#;
    let (_root, engine) = workspace(&[("Views.java", body)])?;
    let rows = matching(&engine, "Views", EMPTY).await?;
    let calls: Vec<_> = rows
        .iter()
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        calls,
        [
            (6, "Collection 'm.values()' is always empty"),
            (9, "Collection 'm.keySet()' is always empty"),
            (12, "Collection 'x' is always empty"),
            (16, "Collection 'y' is always empty"),
            (26, "Collection 'b' is always empty"),
        ],
        "{rows:?}"
    );
    let redundant = matching(&engine, "Views", "RedundantCollectionOperation").await?;
    assert_eq!(redundant.len(), 2, "{redundant:?}");
    assert_eq!(redundant[0]["description"], "Redundant 'values()' call");
    assert_eq!(redundant[1]["description"], "Redundant 'keySet()' call");
    Ok(())
}

#[tokio::test]
async fn empty_values_respect_index_overloads_result_use_and_mutability() -> Result<()> {
    let body = r#"package tester;
import java.util.*;
public class EmptyResults {
    public static void test(String[] args) {
        List<Integer> a = new ArrayList<>();
        a.remove(Integer.valueOf(0));
        a.remove(0);
        List<String> b = Collections.emptyList();
        b.add("value");
        new ArrayList<String>().get(args.length);
        List<Integer> c = new ArrayList<>();
        System.out.println(c.size());
        c.size();
        if (c.isEmpty()) c.add(1);
        System.out.println(c.contains(2));
        Map<Integer,String> m = new HashMap<>();
        System.out.println(m.containsKey(1));
        m.remove(0);
        //noinspection ConstantConditions
        System.out.println(m.size());
        new ArrayList<String>().iterator();
        List<String> normal = new ArrayList<>();
        normal.add("a");
        normal.remove(0);
        List<String> other = new ArrayList<>(Arrays.asList(args));
        other.get(0);
    }
}"#;
    let (_root, engine) = workspace(&[("EmptyResults.java", body)])?;
    let rows = matching(&engine, "EmptyResults", "DataFlowIssue").await?;
    let actual: Vec<_> = rows
        .iter()
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        actual,
        [
            (
                7,
                "The call to 'remove' always fails as an argument is out of bounds"
            ),
            (9, "Immutable object is modified"),
            (
                10,
                "The call to 'get' always fails as an argument is out of bounds"
            ),
        ],
        "{rows:?}"
    );
    let rows = matching(&engine, "EmptyResults", "ConstantValue").await?;
    let actual: Vec<_> = rows
        .iter()
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        actual,
        [
            (12, "Result of 'c.size()' is always '0'"),
            (14, "Condition 'c.isEmpty()' is always 'true'"),
            (17, "Result of 'm.containsKey(1)' is always 'false'"),
        ],
        "{rows:?}"
    );
    let rows = matching(&engine, "EmptyResults", "RedundantCollectionOperation").await?;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["column"], 33);
    assert_eq!(
        rows[0]["description"],
        "'iterator' can be replaced with 'Collections.emptyIterator()'"
    );
    Ok(())
}

#[tokio::test]
async fn inherited_queries_and_updates_use_the_resolved_platform_contract() -> Result<()> {
    let body = r#"package tester;
import java.util.*;
public class Effects {
    public static void run(String[] args, Queue<String> queue, Set<String> set) {
        new WeakHashMap<String,String>().remove("a");
        new IdentityHashMap<String,String>().clear();
        new ArrayDeque<String>().poll();
        (new Vector<String>()).clear();
        new ArrayList<String>().replaceAll(String::trim);
        new HashMap<String,String>().computeIfAbsent("k",String::trim);
        new HashMap<String,String>().merge("x","y",String::concat);
        new ArrayList<String>() {{add("a");}}.clear();
        new ArrayList<String>() { public void clear(){System.out.print("called");} }.clear();
        new ArrayList<String>() {{System.out.println(this);}}.clear();
        queue.peek();
        set.hashCode();
        new ArrayList<String>().containsAll(Arrays.asList(args));
        new ArrayList<String>().toString();
        new java.util.concurrent.CopyOnWriteArraySet<String>().contains("x");
        new PriorityQueue<String>().peek();
    }
}"#;
    let (_root, engine) = workspace(&[("Effects.java", body)])?;
    let rows = matching(&engine, "Effects", "WriteOnlyObject").await?;
    let actual: Vec<_> = rows.iter().map(|p| p["line"].as_u64().unwrap()).collect();
    assert_eq!(actual, [5, 6, 7, 8, 9, 10, 11, 12], "{rows:?}");
    let rows = matching(&engine, "Effects", "IgnoreResultOfCall").await?;
    let actual: Vec<_> = rows
        .iter()
        .map(|p| p["description"].as_str().unwrap())
        .collect();
    assert_eq!(
        actual,
        [
            "Result of 'Queue.peek()' is ignored",
            "Result of 'Set.hashCode()' is ignored",
            "Result of 'AbstractCollection.containsAll()' is ignored",
            "Result of 'AbstractCollection.toString()' is ignored",
            "Result of 'CopyOnWriteArraySet.contains()' is ignored",
            "Result of 'PriorityQueue.peek()' is ignored",
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn repeated_callbacks_do_not_reuse_the_state_at_capture() -> Result<()> {
    let source = r#"package tester;
import java.util.*;
public class Callbacks {
    static void run(List<String> inputs) {
        List<String> unique = new ArrayList<>();
        inputs.forEach(item -> {
            if (unique.stream().noneMatch(item::equals)) {
                unique.add(item);
            }
        });
        Map<String, String> cache = new HashMap<>();
        java.util.function.Function<String,String> lookup = key -> {
            String hit = cache.get(key);
            if (hit == null) cache.put(key, key);
            return hit;
        };
        List<String> captured = new ArrayList<>();
        Runnable task = new Runnable() {
            public void run() {
                captured.clear();
                captured.add("record");
            }
        };
        inputs.forEach(item -> {
            List<String> fresh = new ArrayList<>();
            fresh.clear();
            fresh.add(item);
        });
        task.run();
        lookup.apply("key");
    }
}"#;
    let (_root, engine) = workspace(&[("Callbacks.java", source)])?;
    let rows = matching(&engine, "Callbacks", EMPTY).await?;
    let actual: Vec<_> = rows.iter().map(|p| p["line"].as_u64().unwrap()).collect();
    assert_eq!(actual, [26], "{rows:?}");
    assert_eq!(rows[0]["description"], "Collection 'fresh' is always empty");
    Ok(())
}

#[tokio::test]
async fn report_an_empty_operation_before_its_whole_lifetime_summary() -> Result<()> {
    let body = r#"package tester;
public class Summary {
    public static void main(String[] args) {
        java.util.List<String> items = new java.util.ArrayList<>();
        items.sort(null);
    }
}"#;
    let (_root, engine) = workspace(&[("Summary.java", body)])?;
    let rows = findings(&engine, "Summary", "warning").await?;
    let calls: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == EMPTY || p["inspectionId"] == USAGE)
        .map(|p| {
            (
                p["inspectionId"].as_str().unwrap(),
                p["line"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(calls, [(EMPTY, 5), (USAGE, 4)], "{rows:?}");
    Ok(())
}
