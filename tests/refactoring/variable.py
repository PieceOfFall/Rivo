"""Introduce Java 8 locals without changing call counts, overloads or null guards."""
import argparse
import os
import re
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from tests.support.cli import development as call, read_only
from .support import verify_maven

CASES = [
    ("compute(n)", "initial", "int"),
    ("base[0] + n * 3", "value", "int"),
    ("names.get(0).trim()", "trimmed", "String"),
    ("items.get(0)", "item", "T"),
    ("a + b", "total", "long"),
    ("text.length()", "length", "int"),
]

PROMOTIONS = [
    ("small + i", "promoted", "int"),
    ("small + boxed", "sum", "long"),
    ("boxed * ratio", "scaled", "float"),
    ("small + ratio / rate", "adjusted", "double"),
    ('"id:" + i + boxed', "label", "String"),
    ("i < rate && ok", "permitted", "boolean"),
    ("small << boxed", "shifted", "int"),
    ("-small", "negative", "int"),
    ("!ok", "rejected", "boolean"),
    ("i & boxed", "bits", "long"),
]


def execute(root, dest):
    bin_dir = Path(os.environ["JAVA_HOME"], "bin")
    compiler = bin_dir / "javac"
    version = subprocess.check_output([compiler, "-version"], text=True, stderr=subprocess.STDOUT)
    flags = [] if "1.8." in version else ["--release", "8"]
    dest.mkdir()
    subprocess.run([compiler, *flags, "-encoding", "UTF-8", "-proc:none", "-d", dest,
                    *sorted(root.glob("*.java"))], check=True, timeout=30)
    classes = list(dest.rglob("*.class"))
    assert len(classes) == 2 and all(file.read_bytes()[6:8] == b"\x00\x34" for file in classes)
    bytecode = subprocess.check_output([bin_dir / "javap", "-classpath", dest, "-c", "Promotions"],
                                       text=True, timeout=25)
    targets = re.findall(r"// Method mark:\(([^)]+)\)V", bytecode)
    assert targets == ["I", "J", "F", "D", "Ljava/lang/String;", "Z", "I", "I", "Z", "J"], targets
    print("javap", len(targets), "invocation descriptors", flush=True)
    output = subprocess.check_output([bin_dir / "java", "-cp", dest, "demo.Entry"],
                                     text=True, timeout=10)
    assert output == "12/2/10/RIVO/rivo/l7/false/true", output
    print(version.strip().splitlines()[-1], "major 52", output, flush=True)


def position(source, i):
    return source.count('\n', 0, i) + 1, len(source[:i].rsplit('\n', 1)[-1].encode("utf-16-le")) // 2 + 1


def introduce(binary, root, file, expr, name, expected):
    before = file.read_bytes()
    text = before.decode()
    start = text.index(expr)
    line, column = position(text, start)
    end, last = position(text, start + len(expr))
    request = dict(filePath=file.relative_to(root).as_posix(), startLine=line, startColumn=column,
                   endLine=end, endColumn=last, newName=name)
    plan = read_only(binary, root, "preview_extract_variable", **request)
    assert plan["ok"] and not plan["applied"] and before == file.read_bytes(), plan
    assert plan["variable"] == {"name": name, "type": expected}, plan
    declaration = f"final {expected} {name} = {expr};"
    assert declaration in plan["diff"]
    result = call(binary, root, "extract_variable", dict(request, planId=plan["planId"]))
    assert result["applied"] and result["planId"] == plan["planId"], result
    assert file.read_text().count(declaration) == 1
    print(name, expected, flush=True)


def check(binary, tmp):
    root = tmp / "fixture"
    shutil.copytree(Path(__file__).parents[1] / "fixtures/variable", root)
    (root / "pom.xml").write_text(
        "<project><modelVersion>4.0.0</modelVersion><artifactId>expression</artifactId>"
        "<properties><maven.compiler.release>8</maven.compiler.release></properties></project>")
    file = root / "Entry.java"
    file.write_bytes(file.read_text().replace("\n", "\r\n").encode())
    execute(root, tmp / "before")
    for case in CASES:
        introduce(binary, root, file, *case)
    for case in PROMOTIONS:
        introduce(binary, root, root / "Promotions.java", *case)
    assert file.read_text().count("compute(n)") == 2
    assert b'\n' not in file.read_bytes().replace(b'\r\n', b'')
    execute(root, tmp / "after")


def maven(binary, root, project):
    shutil.copytree(project, root, ignore=shutil.ignore_patterns(".git", "target", "node_modules"))
    if project.name == "spring-petclinic":
        file = root / "src/main/java/org/springframework/samples/petclinic/owner/Owner.java"
        introduce(binary, root, file, "getPets().contains(pet)", "alreadyRegistered", "boolean")
        introduce(binary, root, file, "getPet(name, false)", "matchingPet", "Pet")
        goals = ["-Dtest=OwnerTests,PetControllerTests,ClinicServiceTests", "test"]
    else:
        file = root / "ruoyi-common/src/main/java/com/ruoyi/common/utils/StringUtils.java"
        introduce(binary, root, file, "str.substring(start)", "suffix", "String")
        introduce(binary, root, file, "start + open.length()", "contentStart", "int")
        goals = ["-Dmaven.test.skip=true", "compile"]
    verify_maven(root, project, goals)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default=Path("target/release/rivo"), type=Path)
    parser.add_argument("--project", type=Path, help="Path to spring-petclinic, RuoYi-Java8 or RuoYi-Vue")
    args = parser.parse_args()
    with TemporaryDirectory(prefix="rivo-expressions-") as tmp:
        exe = args.binary.resolve(strict=True)
        if args.project:
            maven(exe, Path(tmp) / "copy", args.project.resolve(strict=True))
        else:
            check(exe, Path(tmp))
