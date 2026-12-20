"""Time a fixed read-only MCP request list and verify every complete wire result on Linux."""

import argparse
from collections import defaultdict
from hashlib import sha256
import json
from math import ceil
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from stdio import Server, elapsed

TOOLS = {"get_file_problems", "get_symbol_info", "analyze_calls", "lint_files"}


def load(path):
    data = json.loads(path.read_bytes())
    requests = data.get("requests") if isinstance(data, dict) else data
    if not isinstance(requests, list) or not 1 <= len(requests) <= 10000:
        raise ValueError("Expected an array of 1 to 10000 [tool, arguments] pairs")
    for i, (name, params) in enumerate(requests, 1):
        if name not in TOOLS or not isinstance(params, dict):
            raise ValueError(f"Unsupported request at position {i}")
    return requests


def digest(value):
    data = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return sha256(data.encode()).hexdigest()


def sample(server, project, requests, reference, expected_errors, validate=None):
    latencies = defaultdict(list)
    fingerprints = []
    for i, (tool, params) in enumerate(requests):
        payload = {"name": tool, "arguments": dict(params, projectPath=str(project))}
        start = time.perf_counter()
        raw = server.call("tools/call", payload)
        ms = elapsed(start)
        body = raw.get("structuredContent") or {}
        if bool(raw.get("isError")) != (i + 1 in expected_errors):
            raise RuntimeError(f"Unexpected success/error status at request {i + 1} ({tool})")
        if (body.get("timedOut") or body.get("more") or body.get("notAnalyzedReason")
                or any(row.get("timedOut") or row.get("notAnalyzedReason")
                       for row in body.get("items", []))):
            raise RuntimeError(f"Incomplete response at request {i + 1} ({tool})")
        if validate is not None:
            validate(i, body)
        fingerprint = digest(raw)
        if reference is not None and reference[i] != fingerprint:
            raise RuntimeError(f"Response changed at request {i + 1} ({tool})")
        fingerprints.append(fingerprint)
        latencies[tool].append(ms)
    return fingerprints, latencies


def summary(values):
    ordered = sorted(values)
    return dict(count=len(values), firstMs=round(values[0], 3),
                totalMs=round(sum(values), 3), p50Ms=round(ordered[ceil(len(ordered) / 2) - 1], 3),
                p95Ms=round(ordered[ceil(len(ordered) * .95) - 1], 3))


def replay(root, requests, *, candidate, baseline=None, rounds=3, expected_errors=(), validate=None):
    errors = set(expected_errors)
    if any(i < 1 or i > len(requests) for i in errors):
        raise ValueError("Expected tool error outside the request list")
    reference = None
    versions = [("candidate", candidate)]
    if baseline:
        versions.insert(0, ("baseline", baseline))
    for turn in range(rounds):
        for label, binary in (versions if turn % 2 == 0 else reversed(versions)):
            with TemporaryDirectory() as cache:
                with Server(binary, root, cache, strict=True) as server:
                    for phase in ("cold", "hot"):
                        prints, times = sample(server, root, requests, reference, errors, validate)
                        if reference is None:
                            reference = prints
                        print(json.dumps(dict(
                            build=label, round=turn + 1, phase=phase, requests=digest(requests),
                            responses=digest(prints), toolErrors=sorted(errors),
                            startupMs=round(server.startup_ms, 3),
                            peakRssBytes=server.rss()["VmHWM"],
                            totalMs=round(sum(map(sum, times.values())), 3),
                            tools={tool: summary(vals) for tool, vals in times.items()},
                        )), flush=True)


def run(args):
    replay(args.root, load(args.requests), candidate=args.bin, baseline=args.compare_bin,
           rounds=args.rounds, expected_errors=args.expect_tool_error)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("root", type=Path)
    cli.add_argument("requests", type=Path, help="Local JSON request list or capture with a requests array")
    cli.add_argument("--bin", default="target/release/rivo")
    cli.add_argument("--compare-bin", help="Alternate with another build and require identical output")
    cli.add_argument("--expect-tool-error", type=int, action="append", default=[], metavar="N",
                     help="Require an identical tool error at 1-based request N in every run")
    cli.add_argument("--rounds", type=int, default=3)
    args = cli.parse_args()
    if not 1 <= args.rounds <= 100:
        cli.error("--rounds must be in 1..100")
    args.root = args.root.resolve(strict=True)
    run(args)
