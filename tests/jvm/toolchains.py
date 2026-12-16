"""Live build tests. Requires JDK 21+, Gradle, Maven and the Kotlin CLI on PATH."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def call(bin_path, root, name, params, **env):
    command = [bin_path, "--root", root, "--profile", "development", "call",
               name, json.dumps(params)]
    result = subprocess.run(command, check=True, text=True, capture_output=True,
                            timeout=420, env={**os.environ, **env})
    return json.loads(result.stdout)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--java25", type=Path)
    config = parser.parse_args()
    exe = config.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as temp:
        for system in ["Gradle", "Maven", "Java and Kotlin"]:
            root = Path(temp, system)
            src = root / "src/main/java/demo"
            src.mkdir(parents=True)
            if system == "Gradle":
                (root / "settings.gradle").write_text("rootProject.name = 'sample'\n")
                (root / "build.gradle").write_text("plugins { id 'java' }\n")
            if system == "Maven":
                (root / "pom.xml").write_text(
                    "<project><modelVersion>4.0.0</modelVersion><groupId>demo</groupId>"
                    "<artifactId>rivo-example</artifactId><version>1.0</version>"
                    "<properties><maven.compiler.release>17</maven.compiler.release>"
                    "</properties></project>")
            if system == "Java and Kotlin":
                (src / "Name.kt").write_text(
                    'package demo\nclass Name { fun get() = Message.word() + " Kotlin" }\n')
                msg = 'new Name().get()'
            else:
                msg = 'word()'
            (src / "Message.java").write_text(
                'package demo; public class Message { public static String word() {return "hello";}'
                'public static void main(String[] args){System.out.println(' + msg + ');} }\n')
            report = call(exe, root, "build_project", {"timeout": 360_000})
            assert report["isSuccess"], report
            if system != "Java and Kotlin":
                assert list(root.rglob("Message.class")), "no output for " + system
            print(system, "compiled", flush=True)
        if config.java25:
            root = Path(temp, "modern")
            root.mkdir()
            (root / "App.java").write_text('void main(){ IO.println("25"); }\n')
            report = call(exe, root, "build_project", {}, RIVO_JAVA_HOME=str(config.java25))
            assert report["isSuccess"], report
            print("Java 25 compact source compiled", flush=True)


if __name__ == "__main__":
    main()
