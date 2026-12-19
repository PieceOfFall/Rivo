//! Small, replaceable SDK layout, built with the selected JDK's actual tools.
use anyhow::Result;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) struct Sdk<'a> {
    jdk: &'a Path,
    work: &'a Path,
    pub home: PathBuf,
}

impl<'a> Sdk<'a> {
    pub fn new(jdk: &'a Path, work: &'a Path) -> Result<Self> {
        let home = work.join("sdk");
        fs::create_dir_all(home.join("bin"))?;
        fs::create_dir_all(home.join("jre/lib"))?;
        fs::create_dir_all(home.join("lib"))?;
        for tool in ["javac", "java"] {
            fs::write(
                home.join(format!("bin/{tool}{}", std::env::consts::EXE_SUFFIX)),
                "",
            )?;
        }
        Ok(Self { jdk, work, home })
    }

    pub fn start(&self, app: &Path) -> Result<super::Client> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rivo"));
        cmd.env("RIVO_JAVA_HOME", &self.home)
            .env("RIVO_CACHE_DIR", self.work.join("cache"));
        super::Client::start(app, &[], cmd)
    }

    fn archive(&self, dir: &Path, dest: &str) -> Result<()> {
        let mut packages = vec!["sample"];
        if dir.join("java").is_dir() {
            packages.push("java");
        }
        self.pack(dir, &self.home.join(dest), &packages)
    }

    fn pack(&self, dir: &Path, dest: &Path, packages: &[&str]) -> Result<()> {
        let temp = dir.join("replacement.jar");
        assert!(
            Command::new(self.jdk.join("bin/jar"))
                .current_dir(dir)
                .arg("cf")
                .arg(&temp)
                .args(packages)
                .status()?
                .success()
        );
        fs::rename(temp, dest)?;
        Ok(())
    }

    pub fn attach(&self, implementation: &str, method: &str) -> Result<()> {
        let out = self.work.join(implementation);
        fs::write(
            out.join("source/sample/Separate.java"),
            format!(
                "package sample; class Separate {{
                void cross(Detached d, Api<String> a) {{ d.{method}(a); }}
            }}"
            ),
        )?;
        fs::write(
            out.join("source/sample/Detached.java"),
            format!(
                "package sample;
                class Detached {{
                    void {method}(Api<String> a) {{ a.run(null); a.run(null); }}
                    void branch(Api<String> a) {{ {method}(a); }}
                    void unrelated(Unrelated other) {{ other.run(null); }}
                    void toolsChain() {{ ToolBox.get().run(null); }}
                    void throughField() {{ Facade.standard.run(null); }}
                    void throughSubtype({implementation} impl) {{ impl.run(null); }}
                }}
                interface Unrelated {{ String run(String s); }}"
            ),
        )?;
        self.archive(&out.join("source"), "src.zip")
    }

    pub fn install_source(&self, filename: &str, text: &str) -> Result<()> {
        let src = self.work.join("source");
        let path = src.join("sample").join(filename);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, text)?;
        assert!(
            Command::new(self.jdk.join("bin/javac"))
                .current_dir(self.work)
                .args(["-proc:none", "-d", "."])
                .arg(path)
                .status()?
                .success()
        );
        self.archive(self.work, "jre/lib/rt.jar")?;
        self.archive(&src, "src.zip")
    }

    pub fn install(&self, name: &str) -> Result<()> {
        let out = self.work.join(name);
        fs::create_dir(&out)?;
        let text = format!(
            "package sample; public interface Api<T> {{ T run(T x); }}
final class {name} implements Api<String> {{ public String run(String x) {{ return x; }} }}
class Facade {{ static Api<String> standard; }}
class Flags {{ protected static final boolean TRACE = false; }}
class Middle extends Flags {{}}
interface Other {{ int count(); }}
class Parent {{ public int count() {{ return 0; }} }}
class Child extends Parent implements Other {{}}"
        );
        fs::write(out.join("Api.java"), text)?;
        fs::create_dir_all(out.join("source/sample"))?;
        fs::write(
            out.join("source/sample/ToolBox.java"),
            "package sample; class ToolBox { static Api<String> get() { return null; } }",
        )?;
        fs::write(
            out.join("source/sample/Signals.java"),
            super::conditional::SIGNALS,
        )?;
        fs::write(
            out.join("source/sample/Inherited.java"),
            super::conditional::INHERITED,
        )?;
        fs::write(
            out.join("source/sample/Dispatch.java"),
            super::dispatch::DISPATCH,
        )?;
        fs::write(out.join("source/sample/Examples.java"),format!("package sample; class Calls {{
           String viaInterface(Api<String> api) {{ return api.run(null); }}
           class Inner {{
              Inner(Api<String> api) {{ api.run(null); }}
              Inner(String s, Api raw) {{ raw.run(s); }}
           }}
           void nested(Api<String> api) {{
              try {{
                 try {{ System.gc(); }} finally {{ System.gc(); }}
              }} finally {{
                 api.run(null);
              }}
           }}
           void repeated(Api<String> api) {{
              try {{
                 System.gc();
              }} finally {{
                 api.run(null); api.run(null);
              }}
           }}
           String viaClass({name} impl) {{ return impl.run(null); }}
           int longList(int a,int b,int c,int d,int e,int f,int g,int h,{name} impl) {{ impl.run(null); return 0; }}
        }}"))?;
        assert!(
            Command::new(self.jdk.join("bin/javac"))
                .current_dir(&out)
                .args([
                    "-d",
                    ".",
                    "Api.java",
                    "source/sample/Examples.java",
                    "source/sample/ToolBox.java",
                    "source/sample/Signals.java",
                    "source/sample/Inherited.java",
                    "source/sample/Dispatch.java",
                ])
                .status()?
                .success()
        );
        fs::create_dir_all(out.join("tools/sample"))?;
        fs::rename(
            out.join("sample/ToolBox.class"),
            out.join("tools/sample/ToolBox.class"),
        )?;
        self.archive(&out.join("tools"), "lib/tools.jar")?;
        self.archive(&out, "jre/lib/rt.jar")?;
        // Add the source-only tool after compiling the runtime classes.
        self.attach(name, "sourceOnly")
    }
}

impl Sdk<'_> {
    pub fn install_object(&self, dependency: Option<&Path>) -> Result<()> {
        let src = self.work.join("source");
        fs::create_dir_all(src.join("java/lang"))?;
        fs::create_dir_all(src.join("sample"))?;
        fs::write(
            src.join("java/lang/Object.java"),
            include_str!("../../fixtures/navigation/call-sdk-object/Object.java"),
        )?;
        fs::write(
            src.join("sample/Aaa.java"),
            include_str!("../../fixtures/navigation/call-sdk-object/Aaa.java"),
        )?;
        // Compile a minimal Java 8 boot class path. Loading these classes
        // into the test JVM would not be permitted or required.
        assert!(
            Command::new(self.jdk.join("bin/javac"))
                .current_dir(self.work)
                .args([
                    "-proc:none",
                    "-source",
                    "8",
                    "-target",
                    "8",
                    "-Xlint:-options",
                    "-d",
                    ".",
                    "source/java/lang/Object.java",
                    "source/sample/Aaa.java"
                ])
                .status()?
                .success()
        );
        if let Some(app) = dependency {
            self.pack(self.work, &self.home.join("jre/lib/rt.jar"), &["java"])?;
            self.pack(&src, &self.home.join("src.zip"), &["java"])?;
            fs::create_dir_all(app.join("deps"))?;
            fs::create_dir_all(app.join(".idea"))?;
            fs::write(
                app.join(".idea/modules.xml"),
                include_str!("../../fixtures/navigation/call-attachments/modules.xml"),
            )?;
            fs::write(
                app.join("sample.iml"),
                include_str!("../../fixtures/navigation/call-attachments/module.xml"),
            )?;
            self.pack(self.work, &app.join("deps/api.jar"), &["sample"])?;
            return self.pack(&src, &app.join("deps/api-sources.jar"), &["sample"]);
        }
        self.archive(self.work, "jre/lib/rt.jar")?;
        self.archive(&src, "src.zip")
    }
}
