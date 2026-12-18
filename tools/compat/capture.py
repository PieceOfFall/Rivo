"""Capture the typed MCP surface from a local IDEA instance with direct tools.

The output intentionally excludes prose, machine-local paths and any tool results.
Requires mcp==1.30.0. Does not run any project tools.
"""

import argparse
import asyncio
import json
from pathlib import Path

import httpx
from mcp import ClientSession
from mcp.client.sse import sse_client


def strip_docs(value):
    if isinstance(value, list):
        return [strip_docs(v) for v in value]
    if isinstance(value, dict):
        return {k: strip_docs(v) for k, v in value.items()
                if k != "description" or isinstance(v, dict)}
    return value


def canonical(value, *, preserve_fields=False, is_fields=False):
    """Keep output property order for the text representation of direct and routed results."""
    if isinstance(value, list):
        return [canonical(item, preserve_fields=preserve_fields) for item in value]
    if not isinstance(value, dict):
        return value
    keys = value if is_fields else sorted(value)
    return {k: canonical(value[k], preserve_fields=preserve_fields,
                         is_fields=preserve_fields and k == "properties") for k in keys}


def write_contract(tools, version, path):
    schemas = {
        tool["name"]: strip_docs(tool["inputSchema"]) for tool in tools
    }
    if len(schemas) < 2:
        raise ValueError("Expected direct tools. Check invocation mode and tool filters.")
    outputs = {
        t["name"]: strip_docs(t["outputSchema"]) for t in tools if "outputSchema" in t
    }
    annotations = {t["name"]: t["annotations"] for t in tools if "annotations" in t}
    payload = {
        "version": version, "schemas": schemas, "outputs": outputs, "annotations": annotations
    }
    ordered = {key: canonical(payload[key], preserve_fields=key == "outputs")
               for key in sorted(payload)}
    path.write_text(json.dumps(ordered, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


async def capture(port, output):
    factory = lambda **kwargs: httpx.AsyncClient(**kwargs, trust_env=False)
    async with sse_client(f"http://127.0.0.1:{port}/sse", httpx_client_factory=factory) as transport:
        async with ClientSession(*transport) as session:
            server = (await session.initialize()).serverInfo
            tools = await session.list_tools()
            items = [t.model_dump(exclude_none=True) for t in tools.tools]
            while tools.nextCursor:
                tools = await session.list_tools(cursor=tools.nextCursor)
                items.extend(t.model_dump(exclude_none=True) for t in tools.tools)
            write_contract(items, server.version, output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("port", type=int, help="Port of a loopback IDEA MCP server")
    parser.add_argument("output", type=Path, help="Destination .json path")
    args = parser.parse_args()
    asyncio.run(asyncio.wait_for(capture(args.port, args.output), timeout=45))
