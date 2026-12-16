"""Compare source overload choices with javac method handles and real execution."""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory

from tests.support.cli import development as call
from .support import verify

TEXT = "Ljava/lang/String;"
MESSAGE = "Lsample/Message;"
TARGETS = [
    ("text", "(int)", "String text(int suffix)", "numberLabel", [24, 27], "(I)" + TEXT),
    ("text", "(String)", "String text(String suffix)", "appendLabel", [23, 26], f"({TEXT}){TEXT}"),
    ("text", "()", "String text()", "plain", [22, 25, 31, 32, 34, 37, 37], "()" + TEXT),
    ("create", "(String)", "Message create(String value)", "fromText", [28], f"({TEXT}){MESSAGE}"),
    ("create", "(int)", "Message create(int value)", "fromNumber", [29], "(I)" + MESSAGE),
    ("present", "()", "boolean present()", "hasText", [30, 33], "()Z"),
]


def execute(root, destination, changed):
    home = Path(os.environ["JAVA_HOME"], "bin")
    version = subprocess.check_output([home / "javac", "-version"], stderr=subprocess.STDOUT, text=True)
    release = [] if "1.8." in version else ["--release", "8"]
    destination.mkdir()
    subprocess.run([home / "javac", *release, "-proc:none", "-encoding", "UTF-8",
                    "-d", destination, root / "Entry.java"], check=True, timeout=35)
    classes = list(destination.rglob("*.class"))
    assert len(classes) == 2 and all(p.read_bytes()[6:8] == bytes([0, 52]) for p in classes)
    output = subprocess.check_output([home / "java", "-cp", destination, "sample.Entry"],
                                     timeout=15, text=True)
    assert output == "AA!A4AA~A6TN9A,B/AB", output
    dump = subprocess.check_output([home / "javap", "-v", "-p", "-classpath", destination,
                                   "sample.Entry"], text=True, timeout=30)
    # Identical method handles can be shared between several call sites.
    bootstrap = dump.split("BootstrapMethods:", 1)[1]
    handles = set(re.findall(r"(?i)invoke(?:virtual|static)\s+sample/Message\.(\w+):(\S+)", bootstrap))
    expected = {(after if changed else before, descriptor)
                for before, _, _, after, _, descriptor in TARGETS}
    assert handles == expected, (handles, expected)
    print(version.strip().splitlines()[-1], len(handles), "handles, major 52", output, flush=True)


def check(binary, tmp):
    project = tmp / "project"
    shutil.copytree(Path(__file__).parents[1] / "fixtures/method_reference", project)
    (project / "pom.xml").write_text(
        "<project><modelVersion>4.0.0</modelVersion><artifactId>references</artifactId>"
        "<properties><maven.compiler.release>8</maven.compiler.release></properties></project>")
    execute(project, tmp / "before", False)
    for before, params, _, _, lines, _ in TARGETS:
        fqn = f"sample.Message.{before}{params}"
        result = call(binary, project, "find_usages", dict(symbolFqn=fqn))
        assert result["ambiguous"] == 0 and [u["startLine"] for u in result["items"]] == lines, result
    for before, _, snippet, after, lines, _ in TARGETS:
        verify(binary, project, "Entry.java", before, after, dict(contextSnippet=snippet),
               {"files": 1, "usages": len(lines)})
        print(snippet, "->", after, len(lines), flush=True)
    execute(project, tmp / "after", True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    args = parser.parse_args()
    with TemporaryDirectory(prefix="rivo-references-") as tmp:
        check(args.binary.resolve(strict=True), Path(tmp))
