"""Semantic acceptance tests for the pinned fixtures in docs/TEST_STRATEGY.md.

Run with python3 -m tests.refactoring.corpus /path/to/fixtures [--binary ...] [--format] [--maven].
Never edits the source fixtures. --maven executes the copied projects.
"""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

from tests.support.cli import development as call
from .support import verify


def format_all(binary, root):
    paths = sorted(str(p.relative_to(root)) for p in root.rglob("*.java"))
    for start in range(0, len(paths), 250):
        args = dict(files=paths[start:start + 250], optimizeImports=True)
        command = [binary, "--root", root, "--profile", "development", "call",
                   "reformat_file", json.dumps(args)]
        subprocess.check_output(command, timeout=120)
        repeat = subprocess.check_output(command, timeout=120)
        assert repeat.strip() == b"ok", repeat[:800]
    print(root.name, len(paths), "Java files formatted twice", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("--binary", default="target/release/rivo", type=Path)
    parser.add_argument("--maven", action="store_true")
    parser.add_argument("--format", action="store_true")
    parser.add_argument("--java8", action="store_true",
                        help="use the Spring Boot 2 fixture with a real JDK 8")
    config = parser.parse_args()
    binary = config.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        names = ["RuoYi-Java8"] if config.java8 else ["spring-petclinic", "RuoYi-Vue"]
        for name in names:
            root = Path(tmp, name)
            shutil.copytree(config.fixtures / name, root, symlinks=True,
                            ignore=shutil.ignore_patterns(".git", "target", "node_modules"))
            if name == "spring-petclinic":
                target = "src/main/java/org/springframework/samples/petclinic/owner/Owner.java"
                result = verify(binary, root, target, "getPet", "findPetById",
                                {"contextSnippet": "getPet(Integer id)"},
                                {"files": 4, "usages": 8})
                text = (root / target).read_text()
                assert "getPet(String name)" in text and "getPet(String name, boolean" in text
                args = ["-Dtest=OwnerTests,PetControllerTests,ClinicServiceTests", "test"]
            else:
                base = "ruoyi-system/src/main/"
                target = base + "java/com/ruoyi/system/mapper/SysUserMapper.java"
                result = verify(binary, root, target, "selectUserByUserName", "findUserByLogin",
                                {}, {"files": 3, "usages": 3})
                xml = (root / base / "resources/mapper/system/SysUserMapper.xml").read_text()
                assert '<select id="findUserByLogin"' in xml
                service = (root / base / "java/com/ruoyi/system/service/impl/SysUserServiceImpl.java").read_text()
                assert "public SysUser selectUserByUserName(" in service
                assert service.count("userMapper.findUserByLogin(") == 2
                args = ["-DskipTests", "compile"]
            print(name, result["affects"], flush=True)
            if config.format:
                format_all(binary, root)
            if config.maven:
                subprocess.run(["mvn", "-B", "--no-transfer-progress", *args],
                               cwd=root, check=True, timeout=900)
                if config.java8:
                    report = call(binary, root, "build_project", {"rebuild": True, "timeout": 170_000})
                    assert report["isSuccess"], report
                    classes = list(root.glob("*/target/classes/**/*.class"))
                    assert classes and all(p.read_bytes()[6:8] == b"\x00\x34" for p in classes)
                    print(name, len(classes), "Java 8 class files after build_project", flush=True)


if __name__ == "__main__":
    main()
