"""Exercise a real Java 8 process with modern tools explicitly isolated."""
import argparse
import json
import os
import re
import subprocess
import shutil
from pathlib import Path
import tempfile

from .toolchains import call

JAVA = """package demo;
import java.util.function.Supplier;
public class Message {
    public static String word() { return "hello"; }
    public static void main(String[] args) {
        Supplier<String> name = Message::word;
        if (!System.getProperty("java.home").startsWith(System.getenv("JAVA_HOME"))) {
            throw new AssertionError("Project JVM and JAVA_HOME disagree");
        }
        System.out.println(System.getProperty("java.specification.version") + ":" + name.get());
    }
}
"""


def project(root, system):
    src = root / "src/main/java/demo"
    src.mkdir(parents=True)
    java = src / "Message.java"
    java.write_text(JAVA)
    if system == "Gradle":
        (root / "settings.gradle").write_text("rootProject.name = 'sample'\n")
        (root / "build.gradle").write_text(
            "plugins { id 'java' }\n"
            "java { sourceCompatibility = JavaVersion.VERSION_1_8\n"
            "       targetCompatibility = JavaVersion.VERSION_1_8 }\n"
        )
    if system == "Maven":
        (root / "pom.xml").write_text(
            "<project><modelVersion>4.0.0</modelVersion><groupId>demo</groupId>"
            "<artifactId>rivo-example</artifactId><version>1.0</version>"
            "<properties><maven.compiler.source>1.8</maven.compiler.source>"
            "<maven.compiler.target>1.8</maven.compiler.target></properties></project>")
    if system == "mixed":
        (src / "Greet.kt").write_text(
            'package demo\nclass Greet { fun say() = Message.word() + " Kotlin" }\n')
        java.write_text(JAVA.replace("name.get()", "new Greet().say()"))
    config = root / ".run"
    config.mkdir()
    (config / "Main.run.xml").write_text(
        '<component name="ProjectRunConfigurationManager"><configuration name="Main" type="Application">'
        '<option name="MAIN_CLASS_NAME" value="demo.Message"/></configuration></component>')
    return java


def check(binary, root, system, env):
    java = project(root, system)
    if system == 'mixed':
        # An explicitly supplied SDK must work without the shell launcher.
        compiler = env.get('RIVO_KOTLIN_HOME') or os.environ.get('RIVO_KOTLIN_HOME')
        if not compiler:
            compiler = Path(shutil.which('kotlinc')).resolve().parents[1]
        env = dict(env, RIVO_KOTLIN_HOME=str(compiler),
                   PATH=str(Path(env['RIVO_JAVA_HOME'], 'bin')))
    status = json.loads(subprocess.check_output([binary, "--root", root, "doctor"],
                                                env={**os.environ, **env}, timeout=30))
    assert status["projectJdk"]["major"] == 8 and status["projectJdk"]["runtimeArchive"], status
    assert status["toolsJdk"]["major"] >= 17 and not status["executedPrograms"], status
    if system == "Gradle" and (status["build"]["gradleMajor"] or 0) >= 9:
        assert status["build"]["hostJdk"] >= 17, status
    if system == "Maven":
        assert status["build"]["hostJdk"] == 8, status
    if system == "mixed":
        assert status["kotlinCompiler"] == "located", status
    report = call(binary, root, "build_project", {"timeout": 240_000}, **env)
    assert report["isSuccess"], report
    if system in ("Maven", "Gradle"):
        classes = list(root.rglob("Message.class"))
        assert classes and all(c.read_bytes()[6:8] == b"\x00\x34" for c in classes), classes
    result = call(binary, root, "execute_run_configuration",
                  {"configurationName": "Main", "timeout": 240_000}, **env)
    expected = "1.8:hello" + (" Kotlin" if system == "mixed" else "")
    assert result["exitCode"] == 0 and result["output"].strip() == expected, result
    java.write_text(JAVA.replace('return "hello"', 'return java.util.List.of("no").get(0)'))
    incompatible = call(binary, root, "build_project", {"timeout": 240_000}, **env)
    assert not incompatible["isSuccess"], incompatible
    assert any(str(p.get("file", "")).endswith("Message.java") and p["kind"] == "ERROR"
               for p in incompatible["problems"]), incompatible
    print(system, "compiled and ran with JDK 8, rejected List.of", flush=True)


def check_overloads(binary, root, env):
    root.mkdir()
    fixture = Path(__file__).parents[1] / "fixtures/jvm/CharsetCalls.java.txt"
    source = root / "CharsetCalls.java"
    shutil.copyfile(fixture, source)
    for level in [8, 9, 10]:
        home = env["RIVO_JAVA_HOME" if level == 8 else "RIVO_TOOLS_JAVA_HOME"]
        cmd = [Path(home, "bin", "javac"), "-XDrawDiagnostics", "-proc:none"]
        if level != 8:
            cmd.extend(["--release", str(level)])
        proc = subprocess.run([*cmd, source.name], cwd=root, text=True,
                              capture_output=True, timeout=60)
        expected = {int(n) for n in re.findall(r"CharsetCalls\.java:(\d+):\d+: compiler\.err", proc.stderr)}
        assert expected == ({6, 8} if level < 10 else set()), proc.stderr
        assert proc.returncode == int(bool(expected)), proc.stderr
        (root / "pom.xml").write_text(
            "<project><artifactId>api</artifactId><properties>"
            f"<java.version>{level}</java.version></properties></project>")
        checked = call(binary, root, "get_file_problems", {"filePath": source.name},
                       **dict(env, RIVO_JAVA_HOME=home))
        found = {p["line"] for p in checked["errors"] if "requires Java" in p["description"]}
        assert found == expected, (level, checked, proc.stderr)
        print("Java", level, "overload checks match javac at", sorted(found), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--java8", type=Path, required=True)
    parser.add_argument("--tools", type=Path, default=Path(os.environ.get("RIVO_TOOLS_JAVA_HOME", os.environ.get("JAVA_HOME", ""))))
    parser.add_argument("--systems", nargs="+", default=["plain", "mixed", "Maven", "Gradle", "overloads"])
    config = parser.parse_args()
    binary = config.binary.resolve(strict=True)
    env = dict(RIVO_JAVA_HOME=str(config.java8.resolve(strict=True)),
               RIVO_TOOLS_JAVA_HOME=str(config.tools.resolve(strict=True)))
    with tempfile.TemporaryDirectory(prefix="rivo sdk ") as tmp:
        for name in config.systems:
            if name == "overloads":
                check_overloads(binary, Path(tmp, name), env)
            else:
                check(binary, Path(tmp, name), name, env)


if __name__ == "__main__":
    main()
