"""Measure repeated JFR analysis over MCP on Linux. Use a disposable recording."""
import argparse
import json
from pathlib import Path
import tempfile
import time

from roundtrip import estimate
from stdio import Server, elapsed


def run(args):
    assert args.samples >= 20
    recording = args.file.resolve(strict=True).relative_to(args.root.resolve(strict=True))
    with tempfile.TemporaryDirectory() as cache, Server(args.bin, args.root, cache) as server:
        def analyze():
            return server.tool('analyze_flight_recording', filePath=str(recording), limit=10)

        start = time.perf_counter()
        report = analyze()
        first = elapsed(start)
        assert report['recording']['bytes'] == args.file.stat().st_size
        assert report['cpu']['javaSamples'] or report['allocations']['sites']
        rss = server.rss()
        times = []
        for _ in range(args.samples):
            start = time.perf_counter()
            result = analyze()
            times.append(elapsed(start))
            assert result == report
        print(json.dumps(dict(recording=report['recording'], samples=args.samples, firstMs=first,
                              analysisMs=estimate(times), firstRss=rss, rss=server.rss())))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bin', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('root', type=Path)
    parser.add_argument('file', type=Path)
    parser.add_argument('--samples', type=int, default=100)
    run(parser.parse_args())
