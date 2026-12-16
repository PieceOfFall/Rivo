"""Measure read-only MCP access after an isolated, offline Gradle import.

The timed loop uses a private generated fixture and never invokes Gradle.
Supply --baseline to alternate the order for two release builds.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from roundtrip import estimate
from stdio import Server, elapsed

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tests"))
from gradle_execution import fixture, put


def sample(binary, project, cache, args):
    with Server(binary, project, cache) as server:
        stats = server.tool("index_project")
        assert stats["files"] >= args.files and not stats["syntaxErrors"], stats
        values = {"deps": [], "external": []}
        for _ in range(args.samples + 1):
            start = time.perf_counter()
            answer = server.tool("analyze_dependencies", module="app", classpath="runtime")
            values["deps"].append(elapsed(start))
            assert answer["resolution"] == "gradle-resolved", answer
            found = {a["name"]: a["version"] for a in answer["libraries"]["items"]}
            assert found == {"example:api": "1", "example:helper": "2", "example:runtime": "1"}, found
            start = time.perf_counter()
            symbols = server.tool("search_symbol", q="demo.Driver", include_external=True)
            values["external"].append(elapsed(start))
            assert any(h["filePath"].endswith("runtime-1.jar!/demo/Driver.class")
                       for h in symbols["items"]), symbols
        print(json.dumps(dict(binary=binary.name, files=stats["files"], samples=args.samples,
                              ms={k: estimate(v[1:]) for k, v in values.items()}, rss=server.rss())),
              flush=True)


def run(args):
    with tempfile.TemporaryDirectory(prefix="rivo-gradle-perf-") as temp:
        project = Path(temp, "project")
        cache = Path(temp, "cache")
        fixture(project, Path(temp))
        for i in range(args.files):
            group = f"bench{int(i / 100)}"
            put(project, f"app/src/main/java/{group}/Item{i}.java",
                f"package {group}; final class Item{i} {{ int value() {{ return {i}; }} }}\n")
        bins = [args.bin]
        if args.baseline:
            bins = [args.baseline, args.bin, args.bin, args.baseline]
        caches = {}
        for binary in bins:
            if binary not in caches:
                data_dir = cache / str(len(caches))
                command = [binary, "--root", project, "--enhanced", "--profile", "development",
                           "call", "sync_gradle_project", '{"offline":true,"timeout":180000}']
                data = subprocess.check_output(command, env={**os.environ, "RIVO_CACHE_DIR": str(data_dir)},
                                               timeout=200)
                assert json.loads(data)["ok"]
                caches[binary] = data_dir
            sample(binary, project, caches[binary], args)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--files", type=int, default=10000)
    parser.add_argument("--samples", type=int, default=100)
    parser.add_argument("--bin", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--baseline", type=Path)
    run(parser.parse_args())
