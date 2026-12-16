"""Verify the real Maven reactor or the selected PetClinic test reports."""
import os
import subprocess
import xml.etree.ElementTree as ET

from tests.support.cli import development as call


def verify_maven(root, source, goals):
    pet = source.name == "spring-petclinic"
    command = ["mvn", "-o", "-B", "--no-transfer-progress"]
    if "RIVO_MAVEN_SETTINGS" in os.environ:
        command.extend(["-s", os.environ["RIVO_MAVEN_SETTINGS"]])
    if "RIVO_MAVEN_REPO" in os.environ:
        command.append("-Dmaven.repo.local=" + os.environ["RIVO_MAVEN_REPO"])
    subprocess.run(command + goals, cwd=root, check=True, timeout=210)
    if pet:
        reports = [ET.parse(p).getroot() for p in root.glob("target/surefire-reports/TEST-*.xml")]
        assert len(reports) >= 3
        totals = [sum(int(r.get(k, 0)) for r in reports) for k in ("tests", "failures", "errors", "skipped")]
        assert totals[0] > 0 and totals[1:] == [0, 0, 0], totals
        print(source.name, totals[0], "tests passed")
    else:
        classes = list(root.glob("*/target/classes/**/*.class"))
        assert len(classes) > 200
        versions = {int.from_bytes(p.read_bytes()[6:8], "big") for p in classes}
        assert versions == ({52} if source.name == "RuoYi-Java8" else {61}), versions
        print(source.name, len(classes), "classes", versions)


def verify(binary, root, target, before, after, binding, counts):
    request = dict(pathInProject=target, symbolName=before, newName=after, **binding)
    original = (root / target).read_bytes()
    preview = call(binary, root, "preview_refactoring", request)
    assert (root / target).read_bytes() == original
    assert preview["ok"] and not preview["applied"] and after in preview["diff"], preview
    result = call(binary, root, "rename_refactoring", request)
    assert result["applied"] and result["affects"] == counts, result
    assert preview["affects"] == result["affects"]
    assert after.encode() in (root / target).read_bytes()
    return result
