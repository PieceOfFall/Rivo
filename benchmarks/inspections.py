"""Verify deterministic, complete Java inspection batches over real projects."""
import argparse
from collections import Counter
import json
import os
from statistics import median
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from stdio import Server, elapsed


def scan(args, files, cache, phase, binary, extra):
    before = os.times()
    start = time.perf_counter()
    rows = []
    with Server(binary, args.root, cache) as server:
        for offset in range(0, len(files), args.batch):
            batch = files[offset:offset + args.batch]
            response = server.tool('lint_files', files=batch, min_severity='warning', timeout=150_000)
            items = response['items']
            if response.get('more') or [i['filePath'] for i in items] != batch:
                raise RuntimeError(f'Incomplete batch starting at {batch[0]}')
            for item in items:
                if item.get('notAnalyzedReason') or item.get('timedOut'):
                    raise RuntimeError(f"File skipped: {item['filePath']}")
                for problem in item['problems']:
                    if problem['severity'] == 'ERROR':
                        raise RuntimeError(f"Unexpected error: {item['filePath']} {problem['line']}")
                    rows.append({**problem, 'filePath': item['filePath']})
        peak = server.rss()['VmHWM']
    after = os.times()
    cpu = after.children_user + after.children_system - before.children_user - before.children_system
    metrics = dict(project=args.root.name, phase=phase, files=len(files),
                   wallMs=round(elapsed(start), 2), cpuMs=round(cpu * 1000, 2),
                   peakRssBytes=peak, total=len(rows),
                   rules=Counter(p.get('inspectionId') for p in rows), **extra)
    print(json.dumps(metrics), flush=True)
    return rows, metrics


def summarize(samples):
    groups = {}
    for row in samples:
        key = (row['build'], row['phase'])
        groups.setdefault(key, []).append(row)
    for (build, phase), group in groups.items():
        center = {field: round(median(r[field] for r in group), 2)
                for field in ('wallMs', 'cpuMs', 'peakRssBytes')}
        summary = dict(project=group[0]['project'], build=build, phase=phase,
                       files=group[0]['files'], samples=len(group), median=center)
        print(json.dumps(summary), flush=True)


def benchmark(args, files):
    builds = [('candidate', args.bin)]
    if args.compare_bin:
        builds.insert(0, ('baseline', args.compare_bin))
    expected, samples = None, []
    paired = len(builds) > 1 or args.rounds > 1
    for turn in range(args.rounds):
        # Each build starts with its own empty Rivo cache. Alternate order
        # between rounds to distribute effects from the OS page cache.
        for label, binary in (builds if turn % 2 == 0 else reversed(builds)):
            with TemporaryDirectory() as cache:
                for phase in ('cold', 'warm'):
                    extra = dict(build=label, round=turn + 1) if paired else {}
                    rows, metrics = scan(args, files, Path(cache), phase, binary, extra)
                    samples.append(metrics)
                    if expected is None:
                        expected = rows
                    elif expected != rows:
                        mismatch = next((i for i, (a, b) in enumerate(zip(expected, rows)) if a != b),
                                        min(len(expected), len(rows)))
                        raise RuntimeError(f'Inspection output changed at row {mismatch + 1} '
                                           f'({label}, {phase}, round {turn + 1})')
    if paired:
        summarize(samples)
    return expected


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('root', type=Path)
    cli.add_argument('--bin', default='target/release/rivo')
    cli.add_argument('--compare-bin', help='Alternate with a baseline executable and require identical diagnostics')
    cli.add_argument('--rounds', type=int, help='Cold/warm pairs per binary (default 2 with --compare-bin, 1 otherwise)')
    cli.add_argument('--files', type=int, help='Require the specified number of .java files')
    cli.add_argument('--batch', type=int, default=40)
    cli.add_argument('--report', type=Path, help='Optional local report containing source lines')
    args = cli.parse_args()
    if not 1 <= args.batch <= 1000:
        cli.error('--batch must be in 1..1000')
    if args.rounds is None:
        args.rounds = 2 if args.compare_bin else 1
    if not 1 <= args.rounds <= 100:
        cli.error('--rounds must be in 1..100')
    args.root = args.root.resolve(strict=True)
    files = sorted(str(p.relative_to(args.root)) for p in args.root.rglob('*.java')
                   if p.is_file() and '.git' not in p.parts)
    if not files or (args.files is not None and len(files) != args.files):
        raise RuntimeError(f'Unexpected Java file count {len(files)}')
    cold = benchmark(args, files)
    if args.report:
        args.report.write_text(json.dumps(cold, ensure_ascii=False) + '\n', encoding='utf-8')


if __name__ == '__main__':
    main()
