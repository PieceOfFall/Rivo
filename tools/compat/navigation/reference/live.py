"""Reproduce search and hierarchy observations on a pinned IDEA installation (Linux)."""

import argparse
import asyncio
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory

import httpx
from mcp import ClientSession
from mcp.client.sse import sse_client

import fixture
import verify
from cases import cases, owner_cases
from expectations import validate
from launch import launch
from trace_checks import verify_events


async def collect(url, project, events, report, result, probes):
    factory = lambda **kwargs: httpx.AsyncClient(**kwargs, trust_env=False)
    async with (
        sse_client(url, sse_read_timeout=180, httpx_client_factory=factory) as (reader, writer),
        ClientSession(reader, writer) as session,
    ):
        await session.initialize()
        for i, (label, (name, options)) in enumerate(probes.items()):
            if events:
                report["offsets"].append(events.stat().st_size)
            raw = await asyncio.wait_for(
                session.call_tool(name, dict(options, projectPath=str(project))), timeout=150
            )
            value = raw.structuredContent
            if value is None:
                blocks = [part.text for part in raw.content if part.type == "text"]
                value = blocks[0] if len(blocks) == 1 else blocks
            report["labels"].append(label)
            report["requests"].append([name, options])
            report["results"].append({"error": bool(raw.isError), "value": value})
            if i % 20 == 0:
                print(f"{i + 1}  {label}", flush=True)
                result.write_text(json.dumps(report, ensure_ascii=False))
        if events:
            report["offsets"].append(events.stat().st_size)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("idea", type=Path, help="Extracted IntelliJ IDEA Linux distribution")
    parser.add_argument("--output", required=True, type=Path, help="A new private directory")
    parser.add_argument("--jdk8", required=True, type=Path)
    parser.add_argument("--origin", default="project", choices=fixture.ORIGINS)
    trace = parser.add_mutually_exclusive_group()
    trace.add_argument("--trace", action="store_true", help="Observe navigation breakpoints")
    trace.add_argument("--owners", action="store_true", help="Observe every compiled owner visit")
    parser.add_argument("--javap", default="javap", help="JDK 25 javap for --trace")
    args = parser.parse_args()
    idea = args.idea.resolve(strict=True)
    jdk = args.jdk8.resolve(strict=True)
    output = args.output.resolve()
    if any(output.is_relative_to(root) for root in [idea, jdk, fixture.SOURCES]):
        parser.error("Use a separate location for output")
    if any(char in str(output) for char in "\r\n"):
        parser.error("Newlines are not allowed in the output path")
    observing = args.trace or args.owners
    if observing:
        verify.check(idea, args.javap)
    else:
        verify.check_build(idea)
    os.umask(0o077)
    output.mkdir(parents=True, exist_ok=False)
    report = {
        "build": verify.BUILD,
        "origin": args.origin,
        "trace": observing,
        "labels": [],
        "requests": [],
        "results": [],
        "offsets": [],
    }
    project, result = output / "project", output / "idea.json"
    with TemporaryDirectory(prefix="isolated-", dir=output) as path:
        work = Path(path)
        report["jdk"] = fixture.sdk(work / "config", jdk)
        fixture.build(work, project, jdk, args.origin)
        probes = owner_cases() if args.owners else cases()
        mode = "owner" if args.owners else "navigation"
        with launch(idea, project, work, output, observing, mode=mode) as (url, events):
            try:
                asyncio.run(collect(url, project, events, report, result, probes))
            finally:
                result.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    if args.owners:
        counts = [int(line.split("\t")[2]) for line in (output / "events.tsv").read_text().splitlines()
                  if line.startswith("scan\t")]
        if len(counts) != len(probes):
            raise RuntimeError(f"Expected {len(probes)} owner scans, observed {len(counts)}")
        print(f"{len(counts)} scans, {sum(counts)} visits")
        return
    validate(report)
    if args.trace:
        verify_events(report, output / "events.tsv")


if __name__ == "__main__":
    main()
