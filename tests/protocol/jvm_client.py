"""Drive Rivo using an external MCP SDK and a real JVM, without a custom client."""

import asyncio
import json
from pathlib import Path
import shutil
import sys
import tempfile

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

from tests.support.client_env import server_env


async def main(binary):
    if not shutil.which("javac"):
        raise SystemExit("Place a JDK with javac on PATH first")
    with tempfile.TemporaryDirectory(prefix="rivo mcp ") as project:
        root = Path(project)
        source = root / "src/demo/Trial.java"
        source.parent.mkdir(parents=True)
        shutil.copyfile(Path(__file__).parents[1] / "fixtures/jvm/Trial.java", source)
        config = StdioServerParameters(
            command=str(binary.resolve()),
            env=server_env(),
            args=["--root", str(root), "--profile", "development", "mcp"],
        )
        async with stdio_client(config) as (read, write), ClientSession(read, write) as client:
            await client.initialize()

            async def call(name, **params):
                response = await client.call_tool(name, {"projectPath": project, **params})
                assert not response.isError, (name, response.content)
                if response.structuredContent is not None:
                    return response.structuredContent
                return response.content[0].text

            file = "src/demo/Trial.java"
            points = await call("get_run_configurations", filePath=file)
            line = points["runPoints"][0]["line"]
            await call("xdebug_set_breakpoints", breakpoints=[{
                "filePath": file, "line": 4, "temporary": True, "enabled": True,
                "isLogMessage": False, "isLogStack": False, "isCaptureThreadDump": False,
                "suspendPolicy": "ALL", "condition": "n == 1",
            }])
            session = await call("xdebug_start_debugger_session", filePath=file, line=line, graceWaitMs=5000)
            assert session["state"] == "paused", session
            stack = await call("xdebug_get_stack")
            assert stack["frames"][0]["file"] == source.as_uri(), stack
            assert stack["frames"][0]["line"] == 4
            assert await call("xdebug_evaluate_expression", expression="n * 4") == "n * 4 = 4"
            edited = await call("xdebug_set_variable", path=["n"], newValue="10")
            assert edited["oldValue"] == "1" and edited["newValue"] == "10"
            step = await call("xdebug_control_session", action="STEP_OVER")
            assert "value = 20" in step["frameValues"], step
            resumed = await call("xdebug_control_session", action="RESUME")
            assert resumed["status"] == "stopped", resumed
            result = await call("xdebug_get_process_output", sessionId=session["sessionId"])
            assert result["output"].splitlines() == ["0", "20", "4", "6"], result
            print("MCP debugger", json.dumps(result), flush=True)


if __name__ == "__main__":
    asyncio.run(asyncio.wait_for(main(Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/rivo")), 120))
