"""Measure cold and warm CLI on a fresh cache, including process startup (Unix)."""
import argparse
import json
import os
from pathlib import Path
import resource
import subprocess
import sys
import tempfile
import time


def measure(binary, root, cache, label):
    start = time.monotonic()
    child = subprocess.Popen(
        [binary, "--root", root, "index"], stdout=subprocess.PIPE,
        env={**os.environ, "RIVO_CACHE_DIR": cache},
    )
    output = child.stdout.read()
    _, status, usage = os.wait4(child.pid, 0)
    elapsed = (time.monotonic() - start) * 1000
    child.returncode = os.waitstatus_to_exitcode(status)
    if child.returncode != 0:
        raise SystemExit(child.returncode)
    result = json.loads(output)
    record = dict(case=label, project=root.name, wallMs=round(elapsed, 2),
                  peakRssBytes=usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024),
                  cacheBytes=sum(f.stat().st_size for f in Path(cache).rglob("*") if f.is_file()),
                  index=result)
    print(json.dumps(record, ensure_ascii=False), flush=True)
    return record


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", default="target/release/rivo")
    parser.add_argument("--reader", help="Read the new cache with a second compatible build")
    parser.add_argument("--max-peak-mib", type=float,
                        help="Fail when the peak RSS of a cold or warm run exceeds this limit")
    parser.add_argument("roots", nargs="+", type=Path)
    args = parser.parse_args()
    for project in args.roots:
        with tempfile.TemporaryDirectory() as cache:
            cold = measure(args.bin, project.resolve(), cache, "cold")
            warm = measure(args.reader or args.bin, project.resolve(), cache, "warm")
            fresh, loaded = cold["index"], warm["index"]
            for key in ("files", "sourceBytes", "symbols", "references", "syntaxErrors"):
                assert fresh[key] == loaded[key], (key, fresh, loaded)
            assert fresh["parsed"] == loaded["loaded"] == fresh["files"]
            assert loaded["parsed"] == 0 and not fresh["warnings"] and not loaded["warnings"]
            if args.max_peak_mib is not None:
                for run in (cold, warm):
                    peak = run["peakRssBytes"] / 2**20
                    if peak > args.max_peak_mib:
                        raise SystemExit(f"{project.name} {run['case']} peak {peak:.1f} MiB "
                                         f"exceeds {args.max_peak_mib} MiB")
