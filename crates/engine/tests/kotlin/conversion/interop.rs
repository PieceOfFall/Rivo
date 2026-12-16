//! Compile and run the original Java caller before and after each migration.
use super::{Fixture, Result, Value, compiler, fs, json};

impl Fixture {
    async fn run_observer(&self) -> Result<Value> {
        fs::create_dir_all(self.root.path().join(".run"))?;
        fs::write(
            self.root.path().join(".run/Observer.run.xml"),
            r#"<component><configuration name="Observer" type="Application"><option name="MAIN_CLASS_NAME" value="demo.Observer"/></configuration></component>"#,
        )?;
        let report = self
            .engine
            .call(
                "execute_run_configuration",
                json!({"configurationName":"Observer"}),
                Default::default(),
            )
            .await?;
        assert_eq!(report["exitCode"], 0, "{report}");
        Ok(report["output"].clone())
    }

    async fn migrate(
        &self,
        classes: &[(&str, &str)],
        caller: &str,
        expected: &str,
        fix: bool,
    ) -> Result<()> {
        let mut paths = vec![];
        for (class, body) in classes {
            self.put(
                &format!("{class}.java"),
                &format!("package demo;\npublic class {class} {{\n{body}\n}}\n"),
            )?;
            paths.push(format!("src/demo/{class}.java"));
        }
        self.put("Observer.java", caller)?;
        assert_eq!(self.run_observer().await?, expected);
        let result = self
            .convert(json!({"file_paths":paths, "fix_external_usages":fix}))
            .await?;
        assert_eq!(result["errors"], json!([]), "{result}");
        assert_eq!(result["converted"].as_array().unwrap().len(), classes.len());
        assert!(result.get("externalUsageFiles").is_none(), "{result}");
        assert_eq!(self.read("Observer.java")?, caller);
        assert_eq!(self.run_observer().await?, expected);
        Ok(())
    }
}

#[tokio::test]
async fn readonly_properties_preserve_jvm_getters_shadowing_and_private_writes() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.migrate(&[
        ("Shelf",r#"
    private String text;
    public String getText(){return text;}
    public void put(String value){this.text=value;}
    public void clear(){text=null;}
    private int count;
    public int getCount(){return count;}
    public void step(){this.count++;}
    public int add(int count){return getCount() + count;}
"#),
        ("Fixed","private int value; public int getValue(){return value;}"),
        ("Meter","private int value; public int getValue(){return value;} public void setValue(int n){value=Math.max(0,n);}"),
        ("Unbound","private int n; public int getN(){return n;} public void setN(int n){n=n;}"),
        ("Manual","private String text; public String content(){return this.text;}"),
    ],r#"package demo;
public class Observer {
    public static void main(String[] args){
        Shelf s=new Shelf(); s.step(); s.put("A");
        System.out.println(s.getText()+":"+s.getCount()+":"+s.add(3));
        s.clear();
        Meter m=new Meter(); m.setValue(-9);
        Unbound u=new Unbound(); u.setN(9);
        System.out.println(s.getText()+":"+m.getValue()+":"+new Manual().content()+":"+u.getN());
    }
}
"#,"A:1:4\nnull:0:null:0\n",true).await?;
    let shelf = f.read("Shelf.kt")?;
    assert!(
        shelf.contains("var text: String? = null\n        private set"),
        "{shelf}"
    );
    assert!(
        shelf.contains("var count: Int = 0\n        private set"),
        "{shelf}"
    );
    assert!(shelf.contains("return this.count + count"), "{shelf}");
    assert!(!shelf.contains("@JvmField"), "{shelf}");
    assert!(f.read("Fixed.kt")?.contains("val value: Int = 0"));
    let meter = f.read("Meter.kt")?;
    assert!(
        meter.contains("set(n) {\n            field = max(0, n)"),
        "{meter}"
    );
    assert!(meter.contains("import kotlin.math.max"));
    Ok(())
}

#[tokio::test]
async fn project_overrides_constructors_and_java_static_calls_still_link() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.migrate(&[
        ("Parent","public int work(){return 2;} public int stable(){return 3;} public int work(int n){return n;}"),
        ("Root","public int base(){ return 1; }"),
        ("Factory","public static int twice(int n){ return n*2; }"),
        ("OnlyStatic","public static int f(){return 7;}"),
        ("Initialized","private static int calls; public Initialized(){calls++;} public static int times(){return calls;}"),
        ("Unused","private Unused(){} public static final int KIND=1; public static int kind(){return KIND;}"),
    ],r#"package demo;
public class Observer extends Parent {
    public int work(){return 9;}
    static class Extra extends Root {}
    public static void main(String[] args){
        new OnlyStatic(); new Initialized();
        Parent p=new Observer();
        System.out.println(Factory.twice(p.work()) + p.work(2) + p.stable() + new Extra().base() + Initialized.times());
    }
}
"#,"25\n",false).await?;
    let parent = f.read("Parent.kt")?;
    assert!(
        parent.contains("open class Parent") && parent.contains("open fun work()"),
        "{parent}"
    );
    assert!(
        !parent.contains("open fun stable") && !parent.contains("open fun work(n:"),
        "{parent}"
    );
    let root = f.read("Root.kt")?;
    assert!(
        root.contains("open class Root") && !root.contains("open fun"),
        "{root}"
    );
    let unused = f.read("Unused.kt")?;
    assert!(
        unused.contains("object Unused {")
            && !unused.contains("constructor")
            && !unused.contains("@JvmStatic"),
        "{unused}"
    );
    Ok(())
}

#[tokio::test]
async fn nullable_arguments_are_not_rejected_before_the_java_code_uses_them() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.migrate(&[
        ("Names",r#"
    public int length(boolean use, String name){if(use)return name.length();return 0;}
    public String safe(String name){if(name==null)return "";return name.trim();}
    public int orZero(String name){return name == null ? 0 : name.length();}
    public int orMinus(String name){return name != null ? name.length() : -1;}
    public int caught(String name){try {return name.length();}catch(NullPointerException e){return -2;}}
    public String label(String name){return "id="+name;}
    public String passthrough(String name){return name;}
    public int choose(boolean ok,int a,int b){return (ok ? a : b)+1;}
    public long total(int[] numbers){long n=0;for(int x:numbers)n+=x;return n;}
"#)
    ],r#"package demo;
public class Observer {
    public static void main(String[] args){
        Names n=new Names();
        System.out.println(n.length(false,null)+":"+n.safe(null)+":"+n.orZero(null)+":"+n.orMinus(null)+":"+n.caught(null));
        System.out.println(n.label(null)+":"+n.passthrough(null)+":"+n.choose(true,4,8)+":"+n.total(new int[]{2147483647,3}));
    }
}
"#,"0::0:-1:-2\nid=null:null:5:2147483650\n",false).await?;
    let names = f.read("Names.kt")?;
    for expected in [
        "length(use: Boolean, name: String?)",
        "return if (name == null) 0 else name.length",
        "return if (name != null) name.length else -1",
        "return name.trim { it <= ' ' }",
        r#"return "id=" + name"#,
        "return (if (ok) a else b) + 1",
        "var n: Long = 0",
        "for (x in numbers) n += x.toLong()",
    ] {
        assert!(names.contains(expected), "expected {expected} in {names}");
    }
    Ok(())
}

#[tokio::test]
async fn inferred_overrides_keep_nullable_parameters_and_virtual_accessors() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.put(
        "Base.java",
        r#"package demo;
public class Base {
    private int code;
    public int getCode(){return code;}
    public int size(String value){return value==null?0:value.length();}
    public int call(){return getCode()+size(null);}
}
"#,
    )?;
    f.put(
        "Checked.java",
        r#"package demo;
public class Checked extends Base {
    public int getCode(){return 7;}
    @Override public int size(String value){if(value==null) return 1; return value.length();}
}
"#,
    )?;
    f.put(
        "Observer.java",
        r#"package demo;
public class Observer {
    public static void main(String[] args){
        Base base=new Checked();
        System.out.println(base.call()+":"+base.size(null));
    }
}
"#,
    )?;
    assert_eq!(f.run_observer().await?, "8:1\n");
    let report = f
        .convert(json!({"file_paths":["src/demo/Base.java","src/demo/Checked.java"]}))
        .await?;
    assert_eq!(report["errors"], json!([]), "{report}");
    let checked = f.read("Checked.kt")?;
    assert!(checked.contains("override fun getCode()"), "{checked}");
    assert!(
        checked.contains("override fun size(value: String?)"),
        "{checked}"
    );
    assert_eq!(f.run_observer().await?, "8:1\n");
    Ok(())
}

#[tokio::test]
async fn unedited_kotlin_client_must_link_before_any_java_file_is_replaced() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    let java = "package demo; public class Gauge {private int level; public int getLevel(){return level;} }";
    let kotlin = "package demo\nfun use(g: Gauge) = g.getLevel() + g.level\n";
    f.put("Gauge.java", java)?;
    f.put("Client.kt", kotlin)?;
    let before = f
        .engine
        .call("build_project", json!({}), Default::default())
        .await?;
    assert_eq!(before["isSuccess"], true, "{before}");
    let result = f
        .convert(json!({"file_paths":["src/demo/Gauge.java"],"fix_external_usages":false}))
        .await;
    let err = result.expect_err(
        "an explicit getter and its synthetic property cannot both become a Kotlin property",
    );
    assert!(
        err.to_string().contains("No files changed") && err.to_string().contains("Client.kt"),
        "{err:#}"
    );
    assert_eq!(f.read("Gauge.java")?, java);
    assert!(f.read("Gauge.kt").is_err());
    assert_eq!(f.read("Client.kt")?, kotlin);

    // Enabling edits should now allow the same migration to complete.
    let fixed = f
        .convert(json!({"file_paths":["src/demo/Gauge.java"],"fix_external_usages":true}))
        .await?;
    assert_eq!(fixed["externalUsageFiles"], json!(["src/demo/Client.kt"]));
    assert_eq!(
        f.read("Client.kt")?,
        "package demo\nfun use(g: Gauge) = g.level + g.level\n"
    );
    let built = f
        .engine
        .call("build_project", json!({}), Default::default())
        .await?;
    assert_eq!(built["isSuccess"], true, "{built}");
    Ok(())
}

#[tokio::test]
async fn computed_setters_do_not_redirect_package_methods_or_intercept_internal_writes()
-> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.put("Math.java","package demo; public final class Math { public static int max(int a,int b){ return a+b+10; } }")?;
    f.migrate(
        &[
            (
                "Meter",
                r#"
    private int level;
    public int getLevel(){return level;}
    public void setLevel(int n){level=Math.max(0,n);}
    public int shifted(int n){return Math.max(1,n);}
"#,
            ),
            (
                "Offset",
                r#"
    private int value;
    public int getValue(){return value;}
    public void setValue(int n){value=java.lang.Math.max(0,n);}
    public void reset(){this.value=-5;}
"#,
            ),
        ],
        r#"package demo;
public class Observer {
    public static void main(String[] args){
        Meter meter=new Meter();
        meter.setLevel(9);
        Offset offset=new Offset();
        offset.setValue(-1);
        System.out.println(meter.getLevel()+":"+meter.shifted(2)+":"+offset.getValue());
        offset.reset();
        System.out.println(offset.getValue());
    }
}
"#,
        "19:13:0\n-5\n",
        false,
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn internal_calls_still_apply_the_setter_after_a_second_render() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.migrate(
        &[(
            "Bounded",
            r#"
    private int level;
    public int getLevel(){return level;}
    public void setLevel(int n){level=Math.max(0,n);}
    public void lower(){setLevel(getLevel()-10);}
    public void setOther(Bounded other){other.setLevel(-7);}
"#,
        )],
        r#"package demo;
public class Observer {
    public static void main(String[] args){
        Bounded item=new Bounded();
        item.setLevel(2);
        item.lower();
        System.out.println(item.getLevel());
        item.setOther(item);
        System.out.println(item.getLevel());
    }
}
"#,
        "0\n0\n",
        false,
    )
    .await?;
    Ok(())
}
