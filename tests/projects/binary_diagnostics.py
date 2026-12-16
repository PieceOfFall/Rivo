"""Compare JAR-only exception diagnostics with javac on real scoped classpaths."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile
import zipfile

from tests.support.cli import development, read_only

TYPES = {
    "Api": "java.io.IOException",
    "Transitive": "java.net.URISyntaxException",
    "Provided": "java.sql.SQLException",
    "RuntimeOnly": "java.util.concurrent.ExecutionException",
    "TestOnly": "java.lang.InterruptedException",
}
MAIN = "src/main/java/Probe.java"
TEST = "src/test/java/Verify.java"


def put(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    return path


def dependency(name, scope="compile"):
    return (f"<dependency><groupId>example</groupId><artifactId>{name.lower()}</artifactId>"
            f"<version>1</version><scope>{scope}</scope></dependency>")


def pom(name, dependencies):
    return ("<project><modelVersion>4.0.0</modelVersion><groupId>example</groupId>"
            f"<artifactId>{name.lower()}</artifactId><version>1</version>"
            "<properties><maven.compiler.source>1.8</maven.compiler.source></properties>"
            f"<dependencies>{dependencies}</dependencies></project>")


def javac(work, files, classpath=None):
    command = [Path(os.environ["JAVA_HOME"], "bin", "javac"), "-XDrawDiagnostics",
               "-proc:none", "-source", "8", "-target", "8", "-d", str(work)]
    if classpath:
        command.extend(["-classpath", os.pathsep.join(map(str, classpath))])
    return subprocess.run(command + files, cwd=work, text=True, capture_output=True, timeout=60)


def archives(work, repo):
    files = [put(work / f"{name}.java", f"""package binary;
public class {name} {{
    public static void check() throws {exc} {{}}
}}""") for name, exc in TYPES.items()]
    compiled = javac(work, files)
    assert compiled.returncode == 0, compiled.stderr
    jars = {}
    for name in TYPES:
        key = name.lower()
        base = repo / "example" / key / "1"
        deps = dependency("Transitive") if name == "Api" else ""
        put(base / f"{key}-1.pom", pom(key, deps))
        jars[name] = base / f"{key}-1.jar"
        with zipfile.ZipFile(jars[name], "w") as archive:
            entry = f"binary/{name}.class"
            assert (work / entry).read_bytes()[6:8] == bytes([0, 52])
            archive.write(work / entry, entry)
    return jars


def source(name, visible):
    # Leave blank lines in the javac oracle for unavailable classes so a
    # missing symbol cannot mask the checked exceptions on the same method.
    calls = [f"        binary.{n}.check();" if n in visible else "" for n in TYPES]
    return "\n".join([f"class {name} {{", "    void check() {", *calls, "    }", "}", ""])


def oracle(work, jars, visible):
    path = put(work / "Oracle.java", source("Oracle", visible))
    result = javac(work, [path], [jars[n] for n in visible])
    assert result.returncode != 0
    errors = re.findall(r"Oracle.java:(\d+):\d+: compiler.err.unreported.exception.need.to.catch.or.throw: ([\w.]+)",
                        result.stderr)
    assert len(errors) == len(visible) == result.stderr.count("compiler.err."), result.stderr
    return [(int(line), "Unhandled exception: " + exc) for line, exc in errors]


def build(root, model):
    if model == "maven":
        dependencies = dependency("Api") + dependency("Provided", "provided")
        dependencies += dependency("RuntimeOnly", "runtime") + dependency("TestOnly", "test")
        put(root / "pom.xml", pom("project", dependencies))
    else:
        put(root / "settings.gradle", "rootProject.name = 'project'\n")
        put(root / "build.gradle", """plugins { id 'java' }
repositories { maven { url = file('repo') } }
java { sourceCompatibility = JavaVersion.VERSION_1_8
       targetCompatibility = JavaVersion.VERSION_1_8 }
dependencies {
    implementation 'example:api:1'
    compileOnly 'example:provided:1'
    runtimeOnly 'example:runtimeonly:1'
    testImplementation 'example:testonly:1'
}
""")
    for path in (MAIN, TEST):
        put(root / path, source(Path(path).stem, TYPES))


def exercise(binary, model, tmp):
    root = tmp / "project"
    repo = root / "repo" if model == "gradle" else tmp / "repo"
    work = tmp / "compiler"
    os.environ["RIVO_CACHE_DIR"] = str(tmp / "cache")
    os.environ["RIVO_MAVEN_REPO"] = str(tmp / "unused" if model == "gradle" else repo)
    jars = archives(work, repo)
    build(root, model)
    if model == "gradle":
        before = read_only(binary, root, "get_file_problems", filePath=MAIN)
        assert not before["errors"], before
        synced = development(binary, root, "sync_gradle_project", {"offline": True, "timeout": 150000})
        assert synced["ok"] and synced["offline"], synced
    main = ["Api", "Transitive", "Provided"]
    tests = list(TYPES) if model == "maven" else ["Api", "Transitive", "TestOnly"]
    expected = {MAIN: oracle(work, jars, main), TEST: oracle(work, jars, tests)}
    for paths in ([MAIN, TEST], [TEST, MAIN]):
        data = read_only(binary, root, "lint_files", files=paths, min_severity="error")
        assert [i["filePath"] for i in data["items"]] == paths, data
        for item in data["items"]:
            path = item["filePath"]
            assert "notAnalyzedReason" not in item and not item.get("timedOut"), item
            actual = [(p["line"], p["description"]) for p in item["problems"]]
            assert actual == expected[path], (model, path, actual, expected[path])
    assert not list(root.rglob("*.class"))
    print(f"{model} JARs: javac agreed on {len(main)} main and {len(tests)} test throws, both batch orders")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    cli.add_argument("--model", choices=("maven", "gradle"))
    args = cli.parse_args()
    for model in [args.model] if args.model else ("maven", "gradle"):
        with tempfile.TemporaryDirectory(prefix="rivo-java8-binary-") as tmp:
            exercise(args.binary.resolve(strict=True), model, Path(tmp))
