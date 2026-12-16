"""Check shadowed Java 8 parameters and chained calls with a real JDK."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from tests.support.cli import development as call
from .support import verify


def run(project, build):
    jdk = Path(os.environ["JAVA_HOME"], "bin")
    version = subprocess.check_output([jdk / "javac", "-version"], stderr=subprocess.STDOUT, text=True)
    release = [] if "1.8." in version else ["--release", "8"]
    build.mkdir()
    subprocess.run([jdk / "javac", *release, "-proc:none", "-encoding", "UTF-8",
                    "-d", build, project / "Entry.java"], check=True, timeout=40)
    classes = list(build.rglob("*.class"))
    assert len(classes) == 5 and all(p.read_bytes()[6:8] == bytes([0, 52]) for p in classes)
    value = subprocess.check_output([jdk / "java", "-cp", build, "sample.Entry"],
                                    text=True, timeout=15)
    assert value == "FABABBAABACBXJTBNXAXB!!", value
    print(version.strip().splitlines()[-1], "major 52", value, flush=True)
    return value


def check(binary, folder):
    project = folder / "project"
    shutil.copytree(Path(__file__).parents[1] / "fixtures/lambda", project)
    (project / "pom.xml").write_text(
        "<project><modelVersion>4.0.0</modelVersion><artifactId>lambda</artifactId>"
        "<properties><maven.compiler.release>8</maven.compiler.release></properties></project>")
    original = run(project, folder / "before")
    for symbol, expected in [
        ("sample.Entry.item", 1),
        ("sample.Item.first()", 9),
        ("sample.Note.title()", 14),
        ("sample.Note.title(String)", 1),
    ]:
        uses = call(binary, project, "find_usages", dict(symbolFqn=symbol))
        assert uses["total"] == expected and uses["ambiguous"] == 0, uses
    for before, after, snippet, count in [
        ("item", "saved", "Item item = new Item", 1),
        ("item", "rendered", "renderer = item ->", 1),
        ("item", "firstItem", "items.forEach(item ->", 1),
        ("item", "secondItem", "items.forEach((Item item) ->", 1),
        ("item", "left", "(item, other) ->", 1),
        ("first", "note", "Note first()", 9),
        ("title", "label", "String title()", 14),
    ]:
        verify(binary, project, "Entry.java", before, after, dict(contextSnippet=snippet),
               {"files": 1, "usages": count})
        print(before, "->", after, count, flush=True)
    edited = (project / "Entry.java").read_text()
    assert 'new Note("!").title("!")' in edited
    assert "renderer.apply(saved)" in edited
    assert run(project, folder / "after") == original


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    args = parser.parse_args()
    with TemporaryDirectory(prefix="rivo-lambda-") as tmp:
        check(args.binary.resolve(strict=True), Path(tmp))
