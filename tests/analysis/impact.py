"""Validate impact evidence on pinned PetClinic overloads and RuoYi mappers."""
import argparse
from pathlib import Path

from tests.support.cli import read_only as call


def clinic(binary, root):
    name = "org.springframework.samples.petclinic.owner.Owner.getPet(Integer)"
    report = call(binary, root, "find_affected_tests", symbolFqn=name)
    tests = report["tests"]
    methods = {t["method"] for t in tests}
    direct = {"shouldUpdatePetName", "shouldAddNewVisitForPet", "shouldFindVisitsByPetId"}
    assert direct <= methods, (direct - methods, methods)
    assert "shouldAllowSamePetNameForDifferentOwners" not in methods
    for test in tests:
        assert test["path"][0] == name
        assert test["path"][-1] == test["symbol"]
    print(root.name, "getPet(Integer)", sorted(methods), flush=True)
    alternate = call(binary, root, "find_affected_tests",
                     symbolFqn=name.replace("Integer", "String"))
    other = {t["method"] for t in alternate["tests"]}
    assert "shouldAllowSamePetNameForDifferentOwners" in other, other
    assert "shouldUpdatePetName" not in other, other
    print(root.name, "getPet(String)", sorted(other), flush=True)


def ruoyi(binary, root):
    report = call(binary, root, "analyze_impact",
                  symbolFqn="com.ruoyi.system.mapper.SysUserMapper.selectUserList")
    endpoints = {(row["method"], row["path"]) for row in report["endpoints"]}
    expected = {("GET", "/system/user/list"), ("POST", "/system/user/export")}
    assert expected <= endpoints, endpoints
    assert "ruoyi-system" in report["modules"] and "ruoyi-admin" in report["modules"]
    print(root.name, sorted(endpoints), report["modules"], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    config = parser.parse_args()
    binary = config.binary.resolve(strict=True)
    for folder in ["RuoYi-Java8", "RuoYi-Vue"]:
        ruoyi(binary, (config.fixtures / folder).resolve(strict=True))
    clinic(binary, (config.fixtures / "spring-petclinic").resolve(strict=True))
