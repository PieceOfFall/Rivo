"""Launch a multi-project Gradle class on a clean cache using strict MCP."""
import argparse
import asyncio
import os
from pathlib import Path
from tempfile import TemporaryDirectory

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

from tests.support.client_env import server_env
from tests.support.module_debug import debug_counter
from .gradle_execution import fixture, MAIN


async def verify(binary, tmp):
    root = tmp / "multi module"
    fixture(root, tmp)
    source = root / MAIN
    text = source.read_text().replace(
        'System.out.println(System.getProperty',
        'int counter = 8;\n        System.out.println(counter + ":" + System.getProperty',
    )
    source.write_text(text)
    stop = next(n for n, line in enumerate(text.splitlines(), 1) if "println" in line)
    server = StdioServerParameters(
        command=str(binary),
        args=["--root", str(root), "--profile", "development", "mcp"],
        env={**server_env(), "RIVO_CACHE_DIR": str(tmp / "cache"),
             **{k: os.environ[k] for k in ("GRADLE_USER_HOME", "GRADLE_OPTS") if k in os.environ}},
    )
    async with stdio_client(server) as streams, ClientSession(*streams) as client:
        await client.initialize()

        output = await debug_counter(client, MAIN, source, stop)
        expected = [s for s in output["output"].splitlines() if s.startswith("9:") and s.endswith(":api:new")]
        assert len(expected) == 1, output["output"][-500:]
        assert not (root / "other/build/classes/java/main/other/Invisible.class").exists()
        assert (root / "app/build/classes/java/main/testapp/Main.class").read_bytes()[6:8] == bytes([0, 52])
        print("Gradle JDWP", expected[0], "major 52, local edit and module isolation verified")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    options = parser.parse_args()
    with TemporaryDirectory(prefix="gradle-debug-") as directory:
        asyncio.run(asyncio.wait_for(verify(options.binary.resolve(strict=True), Path(directory)), 220))
