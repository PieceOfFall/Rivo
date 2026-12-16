"""Add a synthetic edge service to temporary copies of the two RuoYi samples."""
import argparse
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

from tests.support.cli import read_only as call


def exercise(project, binary, tmp):
    root = tmp / "workspace"
    shutil.copytree(project, root, ignore=shutil.ignore_patterns(".git", "target"))
    pom = root / "pom.xml"
    modules = pom.read_text()
    assert "<modules>" in modules
    pom.write_text(modules.replace("<modules>", "<modules><module>edge</module>", 1))
    admin = root / "ruoyi-admin/src/main/resources"
    (admin / "bootstrap.properties").write_text("spring.application.name=portal\n")
    edge = root / "edge"
    edge.mkdir()
    (edge / "pom.xml").write_text("<project><artifactId>edge</artifactId></project>")
    config = edge / "src/main/resources/application.yml"
    config.parent.mkdir(parents=True)
    config.write_text("""spring:
  application:
    name: edge
  cloud:
    gateway:
      routes:
        - id: admin
          uri: lb://portal
          predicates:
            - Path=/v1/system/**
            - Method=GET
          filters:
            - StripPrefix=1
""")
    report = call(binary, root, "trace_gateway_route", path="/v1/system/user/list",
                  httpMethod="GET", includeAdvice=True, timeout=60000)
    assert report["total"] == 1, report["total"]
    gateway = report["items"][0]
    assert gateway["gatewayModule"] == "edge" and gateway["targetModule"] == "ruoyi-admin"
    assert gateway["handlerPath"] == "/system/user/list" and gateway["resolution"] == "local"
    assert len(gateway["handlers"]) == 1
    handler = gateway["handlers"][0]
    assert handler["handler"]["symbol"].endswith("SysUserController.list(SysUser)")
    edges = {call["to"] for call in handler["calls"]}
    for owner in ["ISysUserService", "SysUserServiceImpl", "SysUserMapper"]:
        assert any(target.endswith(f"{owner}.selectUserList(SysUser)") for target in edges)
    statement = next(s for s in handler["sql"] if s["symbol"].endswith("SysUserMapper.selectUserList(SysUser)"))
    assert statement["filePath"].endswith("/mapper/system/SysUserMapper.xml") and statement["line"] == 60
    assert "from sys_user" in statement["text"].lower()
    assert handler["interceptors"] and not handler["truncated"]
    print(project.name, "edge ->", gateway["targetModule"], handler["handler"]["symbol"],
          "->", statement["filePath"], statement["line"], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    args = parser.parse_args()
    for name in ("RuoYi-Java8", "RuoYi-Vue"):
        with TemporaryDirectory() as tmp:
            exercise(args.fixtures / name, args.binary.resolve(strict=True), Path(tmp))
