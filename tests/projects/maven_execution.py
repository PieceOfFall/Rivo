"""Drive selected compilation, Maven launch, and JDWP against a copy of RuoYi."""
import argparse
import asyncio
import os
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

from tests.support.client_env import server_env


async def exercise(args, root, cache):
    shutil.copytree(args.project, root, ignore=shutil.ignore_patterns(".git", "target", ".idea"))
    config = root / ".mvn/maven.config"
    config.parent.mkdir(exist_ok=True)
    with config.open("a") as f:
        f.write("\n--offline\n")
    (root / "probe-logging.xml").write_text('<configuration><root level="OFF"/></configuration>')
    controller = "ruoyi-admin/src/main/java/com/ruoyi/web/controller/system/SysUserController.java"
    target = "ruoyi-admin/src/main/java/testprobe/ReactorProbe.java"
    file = root / target
    file.parent.mkdir(parents=True)
    shutil.copyfile(Path(__file__).parents[1] / "fixtures/jvm/ReactorProbe.java", file)
    stop = next(i for i, s in enumerate(file.read_text().splitlines(), 1) if "println" in s)
    params = StdioServerParameters(
        command=str(args.binary.resolve(strict=True)),
        args=["--root", str(root), "--profile", "development", *(["--enhanced"] if args.profile else []), "mcp"],
        env={**server_env(), "RIVO_CACHE_DIR": str(cache),
             "RIVO_MAVEN_REPO": str(args.repository.resolve(strict=True)),
             **{key: os.environ[key] for key in ("RIVO_MAVEN_SETTINGS", "MAVEN_OPTS") if key in os.environ}},
    )
    async with stdio_client(params) as pipes, ClientSession(*pipes) as client:
        await client.initialize()

        async def call(name, **fields):
            result = await client.call_tool(name, fields)
            assert not result.isError, (name, result.content[0].text[:1200])
            return result.structuredContent if result.structuredContent is not None else result.content[0].text

        result = await call("build_project", filesToRebuild=[controller, target], timeout=90000)
        assert result["isSuccess"], result["problems"][:3]
        assert not (root / "ruoyi-admin/target").exists()
        classes = list(cache.rglob("ReactorProbe.class"))
        assert len(classes) == 1
        version = int.from_bytes(classes[0].read_bytes()[6:8], "big")
        assert version == args.major, version
        print(args.project.name, "selected controller, probe before Maven, major", version, flush=True)
        points = await call("get_run_configurations", filePath=target)
        launcher = dict(filePath=target, line=points["runPoints"][0]["line"], timeout=120000)
        if args.profile:
            report = await call("profile_run_configuration", **launcher, programArguments="profile",
                                limit=50, projectOnly=True)
            assert report["exitCode"] == 0, report["exitCode"]
            assert "RIVO-REACTOR" not in str(report)
            path = "ruoyi-common/src/main/java/com/ruoyi/common/utils/StringUtils.java"
            hits = [site for site in report["cpu"]["hotspots"] + report["allocations"]["sites"]
                    if site.get("filePath") == path and site["methodName"] == "toUnderScoreCase"]
            assert hits, (report["cpu"], report["allocations"]["sites"][:3])
            lines = (root / path).read_text().splitlines()
            for hit in hits:
                assert 0 < hit["line"] <= len(lines)
            print(args.project.name, "cross-module JFR sites",
                  [(hit["line"], hit.get("totalSamples")) for hit in hits], flush=True)
            return
        run = await call("execute_run_configuration", **launcher)
        marker = "RIVO-REACTOR ISysUserService "
        assert run["exitCode"] == 0 and marker + "8" in run["output"], run["output"][-750:]
        print(args.project.name, "Spring bean and MyBatis resource loaded", flush=True)
        await call("xdebug_set_breakpoints", breakpoints=[dict(
            filePath=target, line=stop, temporary=True, enabled=True, isLogMessage=False,
            isLogStack=False, isCaptureThreadDump=False, suspendPolicy="ALL", condition="counter == 8")])
        paused = await call("xdebug_start_debugger_session", **launcher, graceWaitMs=15000)
        assert paused["state"] == "paused", paused["state"]
        stack = await call("xdebug_get_stack")
        assert stack["frames"][0]["line"] == stop, stack["frames"][0]
        assert stack["frames"][0]["file"] == file.as_uri()
        value = await call("xdebug_set_variable", path=["counter"], newValue="9")
        assert value["oldValue"] == "8" and value["newValue"] == "9", value
        resumed = await call("xdebug_control_session", action="RESUME")
        assert resumed["status"] == "stopped", resumed["status"]
        output = await call("xdebug_get_process_output", sessionId=paused["sessionId"])
        assert marker + "9" in output["output"], output["output"][-750:]
        print(args.project.name, "JDWP conditional breakpoint and local edit verified", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--major", type=int, required=True)
    parser.add_argument("--profile", action="store_true", help="Exercise enhanced JFR in place of JDWP")
    options = parser.parse_args()
    with TemporaryDirectory(prefix="reactor-") as tmp:
        asyncio.run(asyncio.wait_for(exercise(options, Path(tmp, "sample"), Path(tmp, "cache")), 300))
