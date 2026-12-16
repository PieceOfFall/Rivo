"""Compile the unmodified and extracted methods with Java 8 as the baseline.

Run from the repository root with python3 -m tests.refactoring.extract.
Use --project to run Maven offline on a disposable copy of a real fixture.
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from tests.support.cli import development as call
from .support import verify_maven


def extract(binary, root, path, method, first, last, name, output, parameters):
    files = {p: p.read_bytes() for ext in ("*.java", "*.kt") for p in root.rglob(ext)}
    lines = (root / path).read_text(encoding="utf-8").splitlines()
    start = next(i for i, text in enumerate(lines) if method in text)
    begin = next(i for i in range(start + 1, len(lines)) if lines[i].strip() == first)
    end = next(i for i in range(begin, len(lines)) if lines[i].strip() == last)
    request = dict(filePath=str(path), startLine=begin + 1, endLine=end + 1, newName=name)
    plan = call(binary, root, "preview_extract_method", request)
    assert plan["ok"] and plan["diff"] and not plan["applied"], plan
    assert all(p.read_bytes() == data for p, data in files.items())
    assert plan["output"]["kind"] == output, plan
    assert [p["name"] for p in plan["parameters"]] == parameters, plan
    applied = call(binary, root, "extract_method", dict(request, planId=plan["planId"]))
    assert applied["applied"] and applied["planId"] == plan["planId"], applied
    assert [p for p, data in files.items() if p.read_bytes() != data] == [root / path]
    assert (root / path).read_text(encoding="utf-8").count(name + "(") == 2
    print(plan["newSignature"], plan["output"], flush=True)


def java8(binary, root, build):
    shutil.copytree(Path(__file__).parents[1] / "fixtures/extract", root)
    home = Path(os.environ["JAVA_HOME"], "bin")
    version = subprocess.check_output([home / "javac", "-version"], stderr=subprocess.STDOUT, text=True)
    release = [] if "1.8." in version else ["--release", "8"]

    def run(dest):
        dest.mkdir()
        subprocess.run([home / "javac", *release, "-proc:none", "-encoding", "UTF-8",
                        "-d", dest, *sorted(root.glob("*.java"))], check=True, timeout=45)
        classes = list(dest.rglob("*.class"))
        assert classes and all(p.read_bytes()[6:8] == bytes([0, 52]) for p in classes)
        result = subprocess.check_output([home / "java", "-Dfile.encoding=UTF-8", "-cp",
                                          dest, "sample.Entry"], timeout=15, encoding="utf-8")
        assert result == "32/2/11/4/ok/null/😀运行/[12, -3, 18]", result
        print(version.strip().splitlines()[-1], "major 52", result, flush=True)
        return result

    original = run(build / "before")
    path = Path("Entry.java")
    extract(binary, root, path, "int total(", "int result = 0;", "}", "accumulate",
            "declaration", ["values", "offset"])
    extract(binary, root, path, "int change(", "if (n > 0) n += values[0]++;",
            "if (n > 0) n += values[0]++;", "increment", "assignment", ["n", "values"])
    extract(binary, root, path, "T read(", "if (in.read() < 0) return null;", "return label;",
            "readOrNull", "return", ["in", "label"])
    extract(binary, root, path, "void append(", 'log.append("😀");', "return;",
            "appendSkipped", "return", ["log"])
    extract(binary, root, path, "void shift(", "int amount = data[i] * steps;", "data[i] += amount;",
            "scaleItem", "void", ["data", "i"])
    assert run(build / "after") == original


def maven(binary, root, project):
    shutil.copytree(project, root, ignore=shutil.ignore_patterns(".git", "target", "node_modules"))
    if project.name == "spring-petclinic":
        path = Path("src/main/java/org/springframework/samples/petclinic/owner/Owner.java")
        extract(binary, root, path, "Pet getPet(Integer id)", "for (Pet pet : getPets()) {",
                "return null;", "lookupSavedPet", "return", ["id"])
        extract(binary, root, path, "void addVisit(", "Pet pet = getPet(petId);",
                'Assert.notNull(pet, "Invalid Pet identifier!");', "requireVisitedPet",
                "declaration", ["petId"])
        goals = ["-Dtest=OwnerTests,PetControllerTests,ClinicServiceTests", "test"]
    else:
        path = Path("ruoyi-common/src/main/java/com/ruoyi/common/utils/StringUtils.java")
        extract(binary, root, path, "String toUnderScoreCase(", "StringBuilder sb = new StringBuilder();",
                "return sb.toString();", "renderUnderscored", "return", ["str"])
        extract(binary, root, path, "boolean inStringIgnoreCase(", "if (str != null && strs != null)",
                "return false;", "containsTrimmed", "return", ["str", "strs"])
        goals = ["-Dmaven.test.skip=true", "compile"]
    verify_maven(root, project, goals)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--project", type=Path, help="Path to spring-petclinic, RuoYi-Java8 or RuoYi-Vue")
    args = parser.parse_args()
    exe = args.binary.resolve(strict=True)
    with TemporaryDirectory(prefix="rivo-extract-") as tmp:
        workspace = Path(tmp) / "project"
        if args.project:
            maven(exe, workspace, args.project.resolve(strict=True))
        else:
            java8(exe, workspace, Path(tmp))
