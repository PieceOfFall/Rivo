"""Verify Java signature edits and compile temporary copies with the selected JDK.

JAVA_HOME and PATH must select the same JDK. Without --project this compiles
and executes a Java 8 corpus. --project uses the requested project's own
offline Maven build and requires its cached dependencies.
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from tests.support.cli import development as call
from .support import verify, verify_maven


def change(binary, root, signature, parameters, counts):
    request = dict(symbolFqn=signature, parameters=parameters)
    files = {p: p.read_bytes() for ext in ("*.java", "*.kt") for p in root.rglob(ext)}
    plan = call(binary, root, "preview_change_signature", request)
    assert plan["ok"] and plan["diff"] and not plan["applied"], plan
    assert all(p.read_bytes() == original for p, original in files.items())
    assert plan["affects"] == dict(zip(("files", "declarations", "usages"), counts)), plan
    result = call(binary, root, "change_signature", dict(request, planId=plan["planId"]))
    assert result["applied"] and result["planId"] == plan["planId"], result
    assert sum(p.read_bytes() != old for p, old in files.items()) == counts[0]
    print(signature, "->", result["newSignature"], result["affects"], flush=True)


def java8(binary, root, build):
    def run(destination):
        destination.mkdir()
        javac = Path(os.environ["JAVA_HOME"], "bin", "javac")
        version = subprocess.check_output([javac, "-version"], stderr=subprocess.STDOUT, text=True)
        release = [] if "1.8." in version else ["--release", "8"]
        subprocess.run([javac, *release, "-proc:none", "-encoding", "UTF-8", "-d", destination,
                        *sorted(root.glob("*.java"))], check=True, timeout=45)
        classes = list(destination.rglob("*.class"))
        assert len(classes) == 3 and all(p.read_bytes()[6:8] == bytes([0, 52]) for p in classes)
        value = subprocess.check_output([javac.parent / "java", "-cp", destination, "test.Entry"],
                                        timeout=15, text=True)
        assert value == "Ada7:Lin5:8:OK", value
        print(version.strip().splitlines()[-1], "major 52", value, flush=True)

    shutil.copytree(Path(__file__).parents[1] / "fixtures" / "signature", root)
    run(build / "before")
    change(binary, root, "test.Api.label(String,int,int)", [
        {"from": 2}, {"from": 1}, {"name": "visible", "type": "boolean", "defaultValue": True}
    ], (3, 2, 2))
    change(binary, root, "test.Entry.wrap(String)", [
        {"name": "tag", "type": "String", "defaultValue": "中文\n\"\\u000a" + chr(0)},
        {"from": 1}, {"name": "time", "type": "long", "defaultValue": -9223372036854775808},
    ], (1, 1, 2))
    run(build / "after")


def mixed(binary, root):
    """Run the original and changed mixed project under its own JDK."""
    source = root / "src/main/java/demo"
    source.mkdir(parents=True)
    (source / "Entry.java").write_text("""package demo;
public class Entry {
    public String combine(String text, int n) { return text + n; }
    public static void main(String[] args) {
        System.out.print(System.getProperty("java.specification.version") + ":" +
                         new Render().组装(new Render().run(new Entry(), 7)));
    }
}
""")
    (source / "Render.kt").write_text("""package demo
class Render {
    fun run(a: Entry, n: Int) = a.combine("Ada", n)
    fun 组装(文本: String): String = 文本
}
""")
    config = root / ".run"
    config.mkdir()
    (config / "Main.run.xml").write_text(
        '<component name="ProjectRunConfigurationManager"><configuration name="Main" type="Application">'
        '<option name="MAIN_CLASS_NAME" value="demo.Entry"/></configuration></component>')

    def execute():
        result = call(binary, root, "execute_run_configuration",
                      {"configurationName": "Main", "timeout": 120000})
        assert result["exitCode"] == 0, result
        text = result["output"].strip()
        assert text.endswith(":Ada7"), result
        print("Java/Kotlin", text, flush=True)
        return text

    original = execute()
    target = (source / "Render.kt").relative_to(root)
    hits = call(binary, root, "search_symbol", {"q": "Render.组装"})["items"]
    assert len(hits) == 1 and hits[0]["filePath"] == str(target), hits
    verify(binary, root, str(target), "组装", "拼接", {}, {"files": 2, "usages": 1})
    assert ".拼接(" in (source / "Entry.java").read_text()
    change(binary, root, "demo.Entry.combine(String,int)", [
        {"from": 2}, {"from": 1},
        {"name": "tag", "type": "String", "defaultValue": "$config\n" + chr(0)},
        {"name": "time", "type": "long", "defaultValue": -9223372036854775808},
    ], (2, 1, 1))
    assert execute() == original


def maven(binary, root, source):
    shutil.copytree(source, root, ignore=shutil.ignore_patterns(".git", "target", "node_modules"))
    pet = source.name == "spring-petclinic"
    if pet:
        change(binary, root, "org.springframework.samples.petclinic.owner.Owner.getPet(Integer)", [
            {"from": 1}, {"name": "traceId", "type": "long", "defaultValue": 11},
        ], (4, 1, 8))
        goals = ["-Dtest=OwnerTests,PetControllerTests,ClinicServiceTests", "test"]
    else:
        change(binary, root, "com.ruoyi.system.service.ISysUserService.insertUserAuth(Long,Long[])",
               [{"from": 2}, {"from": 1}], (3, 2, 1))
        service = root / "ruoyi-system/src/main/java/com/ruoyi/system/service"
        for path in (service / "ISysUserService.java", service / "impl/SysUserServiceImpl.java"):
            text = path.read_text()
            stop = text.index("void insertUserAuth(Long[] roleIds, Long userId)")
            doc = text[text.rindex("/**", 0, stop):stop]
            assert doc.index("@param roleIds") < doc.index("@param userId")
        goals = ["-Dmaven.test.skip=true", "compile"]
    verify_maven(root, source, goals)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--project", type=Path, help="Path to spring-petclinic, RuoYi-Java8 or RuoYi-Vue")
    parser.add_argument("--mixed", action="store_true", help="Exercise a Java and Kotlin project with Rivo")
    config = parser.parse_args()
    exe = config.binary.resolve(strict=True)
    with TemporaryDirectory(prefix="rivo-signature-") as tmp:
        workspace = Path(tmp) / "project"
        if config.project:
            maven(exe, workspace, config.project.resolve(strict=True))
        elif config.mixed:
            mixed(exe, workspace)
        else:
            java8(exe, workspace, Path(tmp))
