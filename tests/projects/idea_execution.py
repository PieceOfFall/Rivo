"""Check isolated IDEA module builds, resources and runtimes on Java 8 or newer."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def iml(release, entries=""):
    level = "1_8" if release == 8 else str(release)
    return f"""<module type="JAVA_MODULE">
    <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_{level}">
      <content url="file://$MODULE_DIR$">
        <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/>
        <sourceFolder url="file://$MODULE_DIR$/spec" isTestSource="true"/>
        <sourceFolder url="file://$MODULE_DIR$/assets" type="java-resource"/>
        <sourceFolder url="file://$MODULE_DIR$/fixtures" type="java-test-resource"/>
        <excludeFolder url="file://$MODULE_DIR$/src/excluded"/>
      </content>
      <orderEntry type="inheritedJdk"/>
      <orderEntry type="sourceFolder" forTests="false"/>
      {entries}
    </component></module>"""


def fixture(root, release):
    modules = "".join(f'<module filepath="$PROJECT_DIR$/{m}/{m}.iml"/>'
                      for m in ("app", "island", "api"))
    write(root / ".idea/modules.xml", f"<project><modules>{modules}</modules></project>")
    write(root / "api/api.iml", iml(8))
    write(root / "app/app.iml", iml(release, '<orderEntry type="module" module-name="api"/>'))
    write(root / "island/island.iml", iml(8))
    write(root / "api/src/example/Api.java", """package example;
public class Api { public static String id() { return "legacy"; } }
""")
    write(root / "app/spec/spec/TestOnly.java", """package spec;
public class TestOnly { String id = example.Api.id() + app.Main.label(); }
""")
    write(root / "island/src/island/Hidden.java", "package island; public class Hidden {}")
    write(root / "api/assets/api.txt", "api")
    write(root / "app/fixtures/test.txt", "tests")
    write(root / "island/assets/hidden.txt", "unrelated")
    expr = '"app"' if release == 8 else 'java.util.List.of("app").get(0)'
    write(root / "app/src/app/Main.java", """package app;
public class Main {
    public static String label(){ return LABEL; }
    static boolean visible(String name) {
        try { Class.forName(name); return true; }
        catch(ClassNotFoundException unavailable) { return false; }
    }
    public static void main(String[] args) {
        ClassLoader loader=Main.class.getClassLoader();
        System.out.print(example.Api.id()+":"+label()+":"+(loader.getResource("api.txt")!=null)
            +":"+visible("island.Hidden")+":"+visible("spec.TestOnly")
            +":"+(loader.getResource("test.txt")!=null)+":"+(loader.getResource("hidden.txt")!=null));
    }
}
""".replace("LABEL", expr))
    write(root / ".run/Main.run.xml", """<component name="ProjectRunConfigurationManager">
  <configuration name="Main" type="Application" factoryName="Application">
    <option name="MAIN_CLASS_NAME" value="app.Main"/><module name="app"/>
  </configuration></component>""")


def verify(binary, root, cache, release):
    fixture(root, release)
    env = dict(os.environ, RIVO_CACHE_DIR=str(cache))

    def call(tool, **kwargs):
        command = [binary, "--root", root, "--profile", "development", "--enhanced",
                   "call", tool, json.dumps(kwargs)]
        return json.loads(subprocess.check_output(command, env=env, timeout=135, text=True))

    def classes():
        return {p.relative_to(cache): p.read_bytes() for p in cache.rglob("*.class")}

    def expect(label):
        expected = label + ":app:true:false:false:false:false"
        for args in [dict(configurationName="Main"), dict(filePath="app/src/app/Main.java", line=8)]:
            run = call("execute_run_configuration", **args)
            assert run.get("output") == expected and run["exitCode"] == 0, run
        print("launch", expected, flush=True)

    report = call("build_project", rebuild=True)
    assert report["isSuccess"], report
    majors = {p.stem: int.from_bytes(data[6:8], "big") for p, data in classes().items()}
    assert majors == {"Main": 44 + release, "Api": 52, "TestOnly": 44 + release, "Hidden": 52}, majors
    print("classfile versions", majors, flush=True)
    expect("legacy")
    def versions():
        return {p.stem: p.stat().st_mtime_ns for p in cache.rglob("*.class")}

    island = root / "island/src/island/Hidden.java"
    before = versions()
    write(island, "package island; public class Hidden { public static final int V=1; }")
    assert call("build_project")["isSuccess"]
    changed = versions()
    assert {k for k in changed if before[k] != changed[k]} == {"Hidden"}, (before, changed)
    old = classes()
    api = root / "api/src/example/Api.java"
    original = api.read_text()
    write(api, original.replace('"legacy"', 'java.util.List.of("bad").get(0)'))
    rejected = call("build_project", rebuild=True)
    assert not rejected["isSuccess"] and "Api.java" in str(rejected["problems"]), rejected
    assert old == classes(), "Failed build replaced the last successful output"
    write(api, original.replace("legacy", "updated"))
    main = root / "app/src/app/Main.java"
    app = main.read_text()
    write(main, app.replace("public class Main {", "public class Main { island.Hidden leak;"))
    denied = call("build_project", filesToRebuild=["app/src/app/Main.java", "api/src/example/Api.java"])
    assert not denied["isSuccess"] and "Main.java" in str(denied["problems"]), denied
    assert old == classes(), "Failed selected build published partial results"
    write(main, app)
    write(root / "island/src/island/Hidden.java", "package island; public class Hidden { bad }")
    selected = call("build_project", filesToRebuild=["app/src/app/Main.java", "api/src/example/Api.java"])
    assert selected["isSuccess"] and old != classes(), selected
    write(root / "app/spec/spec/TestOnly.java", "package spec; public class TestOnly { broken }")
    expect("updated")
    failed = call("build_project")
    assert not failed["isSuccess"], "Full builds must still report broken tests and unrelated sources"
    write(root / "island/src/island/Hidden.java", "package island; public class Hidden {}")
    write(root / "app/spec/spec/TestOnly.java", "package spec; public class TestOnly {}")
    write(root / "api/src/excluded/Broken.java", "class Broken { bad }")
    expect("updated")
    assert call("build_project")["isSuccess"]
    before = versions()
    write(api, original.replace("legacy", "renewed"))
    assert call("build_project")["isSuccess"]
    changed = versions()
    assert {k for k in changed if before[k] != changed[k]} == {"Api", "Main", "TestOnly"}, (before, changed)
    expect("renewed")
    print("module isolation, incremental builds, rollback and source exclusions passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--release", type=int, choices=[8, 17], default=8)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="idea-modules-") as d:
        verify(args.binary, Path(d) / "project", Path(d) / "cache", args.release)
