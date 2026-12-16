"""External MCP client interoperability tests. Run after cargo build with mcp==1.30.0."""
import asyncio
import json
import os
import pathlib
import sys
import tempfile

import httpx
from mcp import ClientSession, StdioServerParameters
from mcp.client.sse import sse_client
from mcp.client.stdio import stdio_client

from tests.support.client_env import server_env
from mcp.client.streamable_http import streamable_http_client

BIN = str(pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/rivo").resolve())


async def check(label, transport):
    async with transport as (r, w, *_), ClientSession(r, w) as session:
        init = await session.initialize()
        assert init.serverInfo.name == "rivo", init
        tools = {t.name for t in (await session.list_tools()).tools}
        assert "read_file" in tools and "execute_tool" in tools
        assert "create_new_file" not in tools
        result = await session.call_tool("search_text", {"q": "alpha"})
        item = json.loads(result.content[0].text)["items"][0]
        assert item["filePath"] == "Test.java" and item["startColumn"] == 7, result
        result = await session.call_tool("read_file", {"file_path": "Test.java"})
        assert result.content[0].text == "L1: class alpha {}", result
        error = await session.call_tool("read_file", {"file_path": "../private"})
        assert error.isError
        print(label, init.protocolVersion, len(tools), "tools, passed", flush=True)


async def main():
    with tempfile.TemporaryDirectory() as root:
        pathlib.Path(root, "Test.java").write_text("class alpha {}")
        params = StdioServerParameters(command=BIN, env=server_env(), args=["--root", root, "mcp"])
        await check("stdio", stdio_client(params))
        process = await asyncio.create_subprocess_exec(
            BIN, "--root", root, "serve", "--port", "0",
            stderr=asyncio.subprocess.PIPE, env={**os.environ, "RUST_LOG": "error"},
        )
        try:
            line = (await process.stderr.readline()).decode()
            assert "http://" in line, line
            url = "http://" + line.split("http://")[1].split("/")[0].strip()
            async with httpx.AsyncClient(trust_env=False) as client:
                for head in ({"Host": "attacker.example"}, {"Origin": "https://untrusted.example"}):
                    r = await client.post(url + "/messages", headers=head)
                    assert r.status_code == 403, r.status_code
                await check("Streamable HTTP", streamable_http_client(url + "/stream",http_client=client))
            await check("SSE", sse_client(url + "/sse"))
        finally:
            if process.returncode is None:
                process.terminate()
            await process.wait()


if __name__ == "__main__":
    asyncio.run(asyncio.wait_for(main(),timeout=30))
