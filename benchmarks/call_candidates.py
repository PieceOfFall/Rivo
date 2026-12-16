"""Measure cold and warm call-target lookup, including ambiguous and missing names."""
import argparse
import hashlib
import json
import re
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from roundtrip import estimate
from stdio import Server, elapsed

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools/compat"))
from calls import unqualified
import sample


def probes():
    plan = "createPlanQueryEngine planQueryEngine planQuickEntry planQuotaExit plan_query_entry planetQEntry"
    return {
        "planqe": plan,
        "plqeng": "createPlanQueryEngine planQueryEngine",
        "rivo": ("makeRivetVoice queryRIVoice queryRivet2Voice renderItemVoice ribVoice "
                 "rivet2Voice rivetVOICE rivetVoice rivet_Voice"),
        "rivv": ("arriveVoice makeRivetVoice queryRivet2Voice rivet2Voice rivetVOICE "
                 "rivetVisualEntry rivetVoice rivet_Voice xRivetVisualEntry"),
        "rivee": "rivetVisualEntry xRivetVisualEntry",
        "words.Dispatch.planQE": plan,
        "words.Dispatch.plqeng": "",
    }


def run(binary, rounds, tmp):
    root = tmp / "fixture"
    sample.create(root)
    unqualified.extend(root)
    expected = probes()
    digests = {}
    with Server(binary, root, tmp / "cache", strict=True) as server:
        def measure(query):
            args = dict(symbolFqn=query, analysisKind="OUTGOING_CALLS", depth=0, timeout=60000)
            start = time.perf_counter()
            reply = server.call("tools/call", dict(name="analyze_calls", arguments=args))
            ms = elapsed(start)
            text = reply["content"][0]["text"]
            # SDK members depend on the project JDK. Check the project subset and
            # verify the complete, ordered response remains stable within a run.
            found = sorted(re.findall(r"^  symbolFqn: words\.Dispatch\.(\w+)\(\)$", text, re.M))
            prefix = "Ambiguous symbolFqn" if expected[query] else "No callable symbol"
            if not reply.get("isError") or not text.startswith(prefix) or found != sorted(expected[query].split()):
                raise RuntimeError(f"Unexpected candidates for {query}: {text[:1200]}")
            digest = hashlib.sha256(text.encode("utf-8")).hexdigest()
            if digests.setdefault(query, digest) != digest:
                raise RuntimeError(f"Unstable candidate order for {query}")
            return ms

        first = measure(next(iter(expected)))
        warmup = [measure(key) for key in expected]
        samples = [measure(key) for _ in range(rounds) for key in expected]
        by_query = [dict(query=key, sha256=digests[key], **estimate(samples[i::len(expected)]))
                    for i, key in enumerate(expected)]
        print(json.dumps(dict(firstMs=round(first, 3), warmup=estimate(warmup), samples=len(samples),
                              rotating=estimate(samples), rss=server.rss(), queries=by_query)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--rounds", type=int, default=20)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    with TemporaryDirectory(prefix="rivo-candidates-") as base:
        run(args.bin, args.rounds, Path(base))
