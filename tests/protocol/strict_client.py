"""Validate direct mode over MCP with the independent Python SDK (1.30)."""
import asyncio
import json
from pathlib import Path
import sys
import tempfile

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

from tests.support.client_env import server_env

from tools.compat.capture import strip_docs

ROOT = Path(__file__).resolve().parents[2]

CONTRACT = json.loads((ROOT / "crates/engine/protocol/idea/2026.3.1.json").read_text())
SKIP = {"open_file_in_editor", "get_all_open_file_paths"}


async def check(binary, root):
    args = ["--root", str(root), "--profile", "autonomous", "mcp"]
    params = StdioServerParameters(command=str(binary), args=args, env=server_env())
    async with stdio_client(params) as (r, w), ClientSession(r, w) as client:
        await client.initialize()
        catalog = await client.list_tools()
        names = set(CONTRACT["schemas"]) - SKIP
        assert len(catalog.tools) == len(names) == 89
        assert names == {t.name for t in catalog.tools}
        mismatches = []
        for tool in catalog.tools:
            raw = tool.model_dump(exclude_none=True)
            for field, expected in [
                ("inputSchema", "schemas"), ("outputSchema", "outputs"),
                ("annotations", "annotations"),
            ]:
                if strip_docs(raw.get(field)) != CONTRACT[expected].get(tool.name):
                    mismatches.append(f"{tool.name}.{field}")
        assert not mismatches, (len(mismatches), mismatches[:8])
        print("89 direct descriptors matched", flush=True)

        async def call(name, **args):
            result = await client.call_tool(name, args)
            assert not result.isError, (name, result.content)
            return result.structuredContent

        file = "src/demo/A.java"
        assert (await call("search_symbol", q="demo.A"))["items"][0]["filePath"] == file
        declaration = await call("get_symbol_info", filePath=file, line=2, column=7)
        assert "class A" in declaration["documentation"] and "symbolInfo" not in declaration
        reference = await call("get_symbol_info", filePath=file, line=4, column=3)
        assert reference["symbolInfo"]["declarationLine"] == 2
        assert reference["documentation"] == declaration["documentation"]
        await call("get_project_modules")
        await call("get_project_dependencies")
        await call("get_file_problems", filePath=file)
        await call("get_run_configurations", filePath=file)
        await call("list_database_connections")
        await call("list_data_extractors")
        await call("inspect_import_file", source={"filePath": str(root / "sample.csv")})
        await call("xdebug_get_debugger_status")
        print("SDK checked structured results", flush=True)


async def main(binary):
    with tempfile.TemporaryDirectory(prefix="rivo-contract-") as folder:
        root = Path(folder)
        src = root / "src/demo"
        src.mkdir(parents=True)
        (src / "A.java").write_text("package demo;\nclass A {\n  public static void main(String[] a) {}\n  A copy;\n}\n")
        (root / "sample.csv").write_text("id,name\n1,小明\n")
        await check(binary, root)


if __name__ == "__main__":
    asyncio.run(asyncio.wait_for(main(Path(sys.argv[1]).resolve()), timeout=60))
