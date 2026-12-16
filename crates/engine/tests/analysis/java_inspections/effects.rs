//! A method's result may be ignored intentionally. Follow the actual overload
//! and the implementation even when it lives in another compilation unit.
use super::{Result, findings, workspace};

#[tokio::test]
async fn pure_returns_cross_files_without_losing_sync_or_effects() -> Result<()> {
    let state = r#"package tester;
public final class State {
    private int count;
    private volatile int current;
    public int read() { return count; }
    public int read(int v) { return count+=v; }
    public synchronized int locked(){return count;}
    public int updated() { return current; }
    public int constant() { return 42; }
    public String text() { return "OK"; }
    public boolean ready() { return true; }
    public String absent() { return null; }
    public int total(int n) { return n + count; }
    public int doubleIt() { return count * 2; }
    public int next() { return ++count; }
    public int clear() { count=0;return 0; }
    public int chained() { return next(); }
    public int pass(int n) { return n; }
    public State self() { return this; }
    public native int external();
    public static native State load();
}"#;
    let body = r#"package tester;
public class Usage {
    public static void run(State s) {
        s.read();
        s.read(1);
        s.locked();
        s.updated();
        new State().constant();
        State.load().text();
        s.ready();
        s.absent();
        s.total(1);
        s.doubleIt();
        s.next();
        s.clear();
        s.chained();
        s.pass(1);
        s.self();
        s.external();
        //noinspection ResultOfMethodCallIgnored
        s.ready();
    }
}"#;
    let (_root, engine) = workspace(&[("State.java", state), ("Usage.java", body)])?;
    for level in ["warning", "strong_warning"] {
        let rows = findings(&engine, "Usage", level).await?;
        let labels: Vec<_> = rows
            .iter()
            .filter(|p| p["inspectionId"] == "IgnoreResultOfCall")
            .map(|p| p["description"].as_str().unwrap())
            .collect();
        assert_eq!(
            labels,
            [
                "Result of 'State.read()' is ignored",
                "Result of 'State.constant()' is ignored",
                "Result of 'State.text()' is ignored",
                "Result of 'State.ready()' is ignored",
                "Result of 'State.absent()' is ignored",
                "Result of 'State.total()' is ignored",
                "Result of 'State.doubleIt()' is ignored",
            ],
            "{rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn write_only_requires_a_fresh_non_escaping_receiver_and_an_instance_write() -> Result<()> {
    let lib = r#"package tester;
public final class Change {
    private int n;
    private volatile int shared;
    private static int counter;
    public int next() {return n++;}
    public void set(int v) {this.n=v;}
    public Change append(int x) {n+=x;return this;}
    public void publish() {shared++;}
    public int global() {return counter++;}
    public void external(Change other) {other.n++;}
    public void show() {n++;System.out.println(n);}
    public int get() {return n;}
    public static native Change create();
}"#;
    let body = r#"package tester;
public class Writes {
    public static int run(Change c) {
        new Change().next();
        new Change().set(2);
        new Change().append(1).append(2);
        new Change().publish();
        new Change().global();
        new Change().external(c);
        new Change().show();
        new Change().append(1).get();
        Change.create().next();
        c.next();
        //noinspection WriteOnlyObject
        new Change().next();
        Runnable task=()->new Change().next();
        java.util.function.IntSupplier result=()->new Change().next();
        task.run();
        return new Change().next()+result.getAsInt();
    }
}
"#;
    let (_root, engine) = workspace(&[("Change.java", lib), ("Writes.java", body)])?;
    let rows = findings(&engine, "Writes", "warning").await?;
    let writes: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "WriteOnlyObject")
        .map(|p| {
            (
                p["line"].as_u64().unwrap(),
                p["column"].as_u64().unwrap(),
                p["description"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        writes,
        [
            (4, 13, "Write-only object"),
            (5, 13, "Write-only object"),
            (6, 13, "Write-only object"),
            (16, 31, "Write-only object"),
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn only_throwaway_platform_mutators_are_write_only() -> Result<()> {
    let src = r#"package tester;
public class Builders {
    public static void run(String[] args) {
        new StringBuilder().append("a").append("b");
        new StringBuffer().reverse();
        new java.util.HashMap<String,String>().put("a","b");
        new java.util.ArrayList<String>().add(args[0]);
        new java.util.HashSet<String>().clear();
        new StringBuilder().append("c").toString();
        new java.io.File(args[0]).delete();
        new java.lang.Thread().start();
        java.util.Arrays.asList(args).set(0, "x");
        StringBuilder b=new StringBuilder();
        b.append("z");
        System.out.println(b);
        class StringBuilder {void append(String s){System.out.println(s);}}
        new StringBuilder().append("test");
    }
}
"#;
    let (_root, engine) = workspace(&[("Builders.java", src)])?;
    let rows = findings(&engine, "Builders", "strong_warning").await?;
    let lines: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "WriteOnlyObject")
        .map(|p| p["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [4, 5, 6, 7, 8], "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn virtual_constant_and_mixed_overloads_do_not_establish_a_pure_contract() -> Result<()> {
    let state = r#"package tester;
public class Virtual {
    private int n;
    public int read() {return n;}
    public int constant() {return 42;}
    public int constant(int v) {return ++n;}
    public static native Virtual load();
}"#;
    let src = r#"package tester;
public class Usage {
    public void test() {
        new Virtual().constant();
        Virtual.load().constant();
        Virtual.load().constant(1);
        Virtual.load().read();
    }
}"#;
    let (_root, engine) = workspace(&[("Virtual.java", state), ("Usage.java", src)])?;
    let rows = findings(&engine, "Usage", "warning").await?;
    let ignored: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "IgnoreResultOfCall")
        .map(|p| p["description"].as_str().unwrap())
        .collect();
    assert_eq!(
        ignored,
        ["Result of 'Virtual.read()' is ignored"],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn source_assertion_contract_requires_the_api_package_and_the_correct_factory() -> Result<()>
{
    let assertion = r#"package org.assertj.core.api;
public class ObjectAssert<T> {
    public native ObjectAssert<T> isNotNull();
    public native ObjectAssert<T> as(String msg);
    public native void isNull();
}"#;
    let entry = r#"package org.assertj.core.api;
public class Assertions {
    public static native <T> ObjectAssert<T> assertThat(T value);
    public static native int count();
}"#;
    let usage = r#"package tester;
import static org.assertj.core.api.Assertions.assertThat;
public class AssertionsUse {
    public void check(String s, Other other) {
        assertThat(s);
        assertThat(s).as("x").isNotNull();
        assertThat(s).isNull();
        org.assertj.core.api.Assertions.count();
        other.isNotNull();
        other.value();
        //noinspection ResultOfMethodCallIgnored
        assertThat(s).isNotNull();
    }
}"#;
    let other = r#"package tester;
public class Other {
    public native Other isNotNull();
    @org.assertj.core.annotation.CheckReturnValue public native int value();
}"#;
    let (_root, engine) = workspace(&[
        ("Assertions.java", entry),
        ("ObjectAssert.java", assertion),
        ("Other.java", other),
        ("AssertionsUse.java", usage),
    ])?;
    let rows = findings(&engine, "AssertionsUse", "warning").await?;
    let ignored: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "IgnoreResultOfCall")
        .map(|p| p["description"].as_str().unwrap())
        .collect();
    assert_eq!(
        ignored,
        [
            "Result of 'ObjectAssert.isNotNull()' is ignored",
            "Result of 'Assertions.count()' is ignored",
            "Result of 'Other.value()' is ignored",
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn locals_require_a_single_fresh_value_and_only_receiver_writes() -> Result<()> {
    let changes = r#"package tester;
public final class Box {
    int n;
    public int next(){return n++;}
    public void set(int k){n=k;}
    public int read(){return n;}
}"#;
    let src = r#"package tester;
public class LocalWrites {
    public int test(Box other) {
        Box a=new Box(); a.next(); a.set(1);
        Box b=new Box(); b.next(); System.out.println(b);
        Box c=new Box(); c.next(); c=other; c.set(2);
        Box d=new Box(); d.set(2); Box alias=d; alias.set(4);
        Box e=new Box(); e.set(2);
        Box f=new Box(); f.next(); Runnable r=()->f.next(); r.run();
        Box g=new Box();
        //noinspection WriteOnlyObject
        Box h=new Box(); h.next();
        return e.read();
    }
}"#;
    let (_root, engine) = workspace(&[("Box.java", changes), ("LocalWrites.java", src)])?;
    let rows = findings(&engine, "LocalWrites", "warning").await?;
    let locations: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "WriteOnlyObject")
        .map(|p| (p["line"].as_u64().unwrap(), p["column"].as_u64().unwrap()))
        .collect();
    assert_eq!(locations, [(4, 13)], "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn construction_can_expose_the_receiver_before_the_call() -> Result<()> {
    let src = r#"package tester;
public class Shared {
    static final class Escaping {
        int n;
        static Escaping instance;
        Escaping(){ instance=this; }
        void set(int v){n=v;}
    }
    static class Virtual<T> {
        int n;
        Virtual<T> touch(){n++;return this;}
    }
    public static void run() {
        new Escaping().set(1);
        new Virtual<String>().touch();
    }
}"#;
    let (_root, engine) = workspace(&[("Shared.java", src)])?;
    let rows = findings(&engine, "Shared", "warning").await?;
    assert!(
        !rows.iter().any(|r| r["inspectionId"] == "WriteOnlyObject"),
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn initializers_and_inherited_updates_may_publish_the_new_instance() -> Result<()> {
    let src = r#"package tester;
public class Publish {
    private static Object seen;
    static Object remember(Object x) {seen=x;return x;}
    static final class InBlock {
        int n;
        {seen=this;}
        void set(int v){n=v;}
    }
    static final class InField {
        private final Object handle=remember(this);
        int n;
        void set(int v){n=v;}
    }
    static class Base {
        int n;
        final void set(int v){n=v;}
    }
    static final class Child extends Base {
        Child(){seen=this;}
    }
    public static void run() {
        new InBlock().set(1);
        new InField().set(1);
        new Child().set(1);
    }
}"#;
    let (_root, engine) = workspace(&[("Publish.java", src)])?;
    let rows = findings(&engine, "Publish", "warning").await?;
    assert!(
        !rows.iter().any(|r| r["inspectionId"] == "WriteOnlyObject"),
        "{rows:?}"
    );
    Ok(())
}
