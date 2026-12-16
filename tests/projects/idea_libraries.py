"""Compile local Java 8 libraries and verify IDEA classpath selection and cache invalidation."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile

from .idea_execution import iml, write


def jar(dest, classes, name):
    dest.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(dest, "w") as out:
        out.write(classes / f"ext/{name}.class", f"ext/{name}.class")


def archives(work, root, repo):
    sources = work / "sources"
    compiled = work / "compiled"
    compiled.mkdir()
    for name in ["ApiText", "RuntimeEntry", "CompileOnly", "TestHelp", "Inner", "Nested", "Repo"]:
        value = "first" if name == "ApiText" else name
        write(sources / f"{name}.java", f"""package ext;
/** Documentation for the {name} library. */
public final class {name} {{ public static final String TEXT = "{value}"; }}
""")
    javac = Path(os.environ["JAVA_HOME"], "bin", "javac")
    version = subprocess.check_output([javac, "-version"], text=True, stderr=subprocess.STDOUT)
    target = [] if "1.8." in version else ["--release", "8"]
    command = [javac, *target, "-proc:none", "-d", compiled]
    subprocess.run([*command, *sorted(sources.glob("*.java"))], check=True, timeout=45)
    jar(root / "vendor jars/api.jar", compiled, "ApiText")
    with ZipFile(root / "vendor jars/source bundle.zip", "w") as src:
        src.write(sources / "ApiText.java", "ext/ApiText.java")
    for name in ["RuntimeEntry", "TestHelp", "CompileOnly"]:
        jar(root / f"app/extras/{name}.jar", compiled, name)
    jar(root / "api/bundle/inner.jar", compiled, "Inner")
    jar(root / "api/bundle/nested/nested.jar", compiled, "Nested")
    jar(repo / "company/tool/1/tool-1.jar", compiled, "Repo")
    alt = sources / "ApiText.java"
    write(alt, alt.read_text().replace("first", "later"))
    subprocess.run([*command, alt], check=True, timeout=45)
    jar(work / "updated.jar", compiled, "ApiText")


def fixture(root):
    write(root / ".idea/modules.xml", """<project><modules>
      <module filepath="$PROJECT_DIR$/api/api.iml"/>
      <module filepath="$PROJECT_DIR$/app/app.iml"/>
    </modules></project>""")
    write(root / ".idea/libraries/alias.xml", """<component name="libraryTable">
      <library name="shared">
        <CLASSES><root url="jar://$PROJECT_DIR$/vendor%20jars/api.jar!/"/></CLASSES>
        <SOURCES><root url="jar://$PROJECT_DIR$/vendor%20jars/source%20bundle.zip!/"/></SOURCES>
      </library>
    </component>""")
    write(root / "api/api.iml", iml(8, """
      <orderEntry type="library" exported="" name="shared" level="project"/>
      <orderEntry type="module-library"><library name="inside">
        <CLASSES><root url="file://$MODULE_DIR$/bundle"/></CLASSES>
        <jarDirectory url="file://$MODULE_DIR$/bundle" recursive="true"/>
      </library></orderEntry>"""))
    extras = "".join(f"""
      <orderEntry type="module-library" scope="{scope}">
        <library name="{name}"><CLASSES><root url="jar://$MODULE_DIR$/extras/{name}.jar!/"/></CLASSES></library>
      </orderEntry>""" for name, scope in [("CompileOnly", "PROVIDED"), ("TestHelp", "TEST"),
                                           ("RuntimeEntry", "RUNTIME")])
    write(root / "app/app.iml", iml(8, """
      <orderEntry type="module" module-name="api"/>
      <orderEntry type="module-library"><library name="repo">
        <CLASSES><root url="jar://$MAVEN_REPOSITORY$/company/tool/1/tool-1.jar!/"/></CLASSES>
      </library></orderEntry>""" + extras))
    write(root / "api/src/api/Api.java", """package api;
public class Api {
    public static String text(){return ext.ApiText.TEXT+":"+ext.Inner.TEXT+":"+ext.Nested.TEXT;}
}""")
    write(root / "app/src/app/Main.java", """package app;
import ext.ApiText;
public class Main {
    static void check(ext.CompileOnly provided) {}
    static boolean present(String name) {
        return Main.class.getClassLoader().getResource("ext/"+name+".class")!=null;
    }
    public static void main(String[] args){
        System.out.print(api.Api.text()+":"+ApiText.TEXT+":"+ext.Repo.TEXT);
        for(String key:new String[]{"Inner","Nested","RuntimeEntry","ApiText","CompileOnly","TestHelp"})
            System.out.print(":"+present(key));
    }
}""")
    write(root / "app/spec/spec/Check.java", """package spec;
class Check {ext.CompileOnly provided; ext.TestHelp test;}
""")


def verify(work, binary):
    root = work / "app-project"
    repo = work / "local-maven"
    fixture(root)
    archives(work, root, repo)
    env = dict(os.environ, RIVO_CACHE_DIR=str(work / "cache"), RIVO_MAVEN_REPO=str(repo))

    def call(tool, **args):
        output = subprocess.check_output([binary, "--root", root, "--profile", "development",
                                          "--enhanced", "call", tool, json.dumps(args)], timeout=100, env=env)
        return json.loads(output)

    def expect(value):
        result = call("execute_run_configuration", filePath="app/src/app/Main.java", line=8)
        expected = f"{value}:Inner:Nested:{value}:Repo:true:true:true:true:false:false"
        assert result.get("output") == expected and result["exitCode"] == 0, result
        print("runtime", expected, flush=True)

    build = call("build_project")
    assert build["isSuccess"], build
    expect("first")
    expected = {
        "compile": {"shared", "repo", "CompileOnly"},
        "runtime": {"shared", "inside", "repo", "RuntimeEntry"},
        "testCompile": {"shared", "repo", "CompileOnly", "TestHelp"},
        "test": {"shared", "inside", "repo", "RuntimeEntry", "TestHelp", "CompileOnly"},
    }
    for scope, names in expected.items():
        result = call("analyze_dependencies", module="app", classpath=scope)
        libs = result["libraries"]
        assert result["resolution"] == "idea-libraries" and not libs["incomplete"], result
        assert {a["name"] for a in libs["items"]} == names, result
        assert str(work) not in json.dumps(result)
        print(scope, sorted(names), flush=True)
    hits = call("search_symbol", q="ext.ApiText", include_external=True)
    assert any("source bundle.zip" in x["filePath"] for x in hits["items"]), hits
    info = call("get_symbol_info", filePath="app/src/app/Main.java", line=2, column=14)
    assert "Documentation for the ApiText library" in json.dumps(info), info
    assert "source bundle.zip" in info["symbolInfo"]["declarationFile"], info
    target = root / "vendor jars/api.jar"
    old = target.stat()
    target.write_bytes((work / "updated.jar").read_bytes())
    assert target.stat().st_size == old.st_size
    os.utime(target, ns=(old.st_atime_ns, old.st_mtime_ns))
    expect("later")
    app = root / "app/src/app/Main.java"
    source = app.read_text()
    for forbidden in ["ext.Inner", "ext.RuntimeEntry", "ext.TestHelp"]:
        write(app, source.replace("public class Main {", f"public class Main {{ {forbidden} leaked;"))
        result = call("build_project", filesToRebuild=["app/src/app/Main.java"])
        assert not result["isSuccess"] and "Main.java" in str(result["problems"]), result
    print("archive sources, same-size replacement and visibility checks passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    with tempfile.TemporaryDirectory(prefix="idea-libraries-") as temp:
        verify(Path(temp), parser.parse_args().binary)
