"""Read-only checks against the pinned Spring Boot 2 and 3 samples."""
import argparse
from pathlib import Path

from tests.support.cli import read_only as call


def user_list(executable, root):
    service = call(executable, root, "find_spring_beans",
                   type="com.ruoyi.system.service.ISysUserService")
    assert service["total"] == 1, service
    bean = service["beans"][0]
    assert bean["symbol"] == "com.ruoyi.system.service.impl.SysUserServiceImpl"
    mapper = next(d for d in bean["dependencies"] if d["name"] == "userMapper")
    assert mapper["selected"] == "sysUserMapper", mapper
    controller = call(executable, root, "find_spring_beans", name="sysUserController")
    service_dep = next(d for d in controller["beans"][0]["dependencies"] if d["name"] == "userService")
    assert service_dep["selected"] == bean["name"], service_dep
    print(root.name, "controller ->", bean["name"], "->", mapper["selected"], flush=True)
    trace = call(executable, root, "trace_http_endpoint", path="/system/user/list", httpMethod="GET")
    assert trace["total"] == 1, trace
    match = trace["items"][0]
    assert match["handler"]["symbol"].endswith("SysUserController.list(SysUser)"), match
    targets = [c["to"] for c in match["calls"]]
    for suffix in ["ISysUserService", "SysUserServiceImpl", "SysUserMapper"]:
        assert any(t.endswith(f"{suffix}.selectUserList(SysUser)") for t in targets), targets
    sql = next(q for q in match["sql"] if q["symbol"].endswith("SysUserMapper.selectUserList(SysUser)"))
    assert sql["filePath"].endswith("system/SysUserMapper.xml"), sql
    assert sql["dynamic"] and "from sys_user" in sql["text"].lower(), sql
    print(root.name, "GET /system/user/list ->", sql["filePath"], sql["line"], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    config = parser.parse_args()
    for project in ["RuoYi-Java8", "RuoYi-Vue"]:
        user_list(config.binary.resolve(strict=True), (config.fixtures / project).resolve(strict=True))
