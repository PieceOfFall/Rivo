"""Measure MCP diagnostics across real Java 8 Maven compile classpaths."""
import argparse
import json
import os
from pathlib import Path
import shutil
import tempfile
import time

from roundtrip import estimate
from stdio import Server, elapsed


def probes(root):
    files = []
    for module in sorted(root.glob("ruoyi-*/src/main/java")):
        name = module.parents[2].name.replace("-", "_")
        probe = module / "bench" / name / "ReadResource.java"
        probe.parent.mkdir(parents=True, exist_ok=False)
        probe.write_text(f"""package bench.{name};
import org.springframework.core.io.Resource;
class ReadResource {{
    Object read(Resource file) {{ return file.getInputStream(); }}
    Object safe(Resource file) throws java.io.IOException {{ return file.getInputStream(); }}
}}
""")
        files.append(probe.relative_to(root).as_posix())
    assert len(files) == 6, files
    return files


def run(args, base):
    os.environ["RIVO_MAVEN_REPO"] = str(args.repository.resolve(strict=True))
    root = shutil.copytree(args.root, base / "RuoYi-Java8", symlinks=True,
                           ignore=shutil.ignore_patterns(".git", "target", ".idea"))
    paths = probes(root)
    with Server(args.bin, root, base / "cache", strict=True) as server:
        def check(path):
            start = time.perf_counter()
            report = server.tool("get_file_problems", filePath=path, errorsOnly=True, timeout=30000)
            ms = elapsed(start)
            assert not report.get("timedOut"), report
            actual = [(e["line"], e["description"]) for e in report["errors"]]
            assert actual == [(4, "Unhandled exception: java.io.IOException")], report
            return ms

        first = [round(check(path), 3) for path in paths]
        same = [check(paths[-1]) for _ in range(args.samples)]
        rotating = [check(paths[n % len(paths)]) for n in range(args.samples)]
        print(json.dumps(dict(samples=args.samples, firstMs=first, rss=server.rss(),
                              repeated=estimate(same), rotating=estimate(rotating))), flush=True)
        if args.max_p95_ms and estimate(rotating)["p95"] > args.max_p95_ms:
            raise SystemExit("Cross-module diagnostics exceeded the requested P95")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--bin", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--samples", type=int, default=120)
    parser.add_argument("--max-p95-ms", type=float)
    with tempfile.TemporaryDirectory(prefix="rivo-jar-bench-") as tmp:
        run(parser.parse_args(), Path(tmp))
