"""Linux MCP end-to-end benchmark with validated results and a fresh cache."""
import argparse
import json
import math
import os
from pathlib import Path
import select
import tempfile
import time

from fixture import create, filename, source
from stdio import Server, elapsed


def estimate(samples):
    values = sorted(samples)
    return {name: round(values[math.ceil(len(values) * frac) - 1], 3)
            for name, frac in (('p50', .50), ('p95', .95), ('max', 1))}


def proc_ticks(pid):
    fields = Path('/proc', str(pid), 'stat').read_text().split(') ', 1)[1].split()
    return int(fields[11]) + int(fields[12])


def idle_cpu(server, seconds):
    # Observe an idle window and reject any unexpected server traffic.
    start = time.monotonic()
    before = proc_ticks(server.process.pid)
    if select.select([server.process.stdout], [], [], seconds)[0]:
        raise RuntimeError('unexpected message during idle sample')
    used = proc_ticks(server.process.pid) - before
    return round(100 * used / os.sysconf('SC_CLK_TCK') / (time.monotonic() - start), 3)


def queries(server, size, i):
    row = (i * 71) % size
    next_row = (row + 1) % size
    name = f'Ledger{row:04d}'
    start = time.perf_counter()
    results = server.tool('search_symbol', q=name, limit=12)
    assert results['items'][0]['filePath'] == filename(row), results
    search = elapsed(start)
    start = time.perf_counter()
    symbol = server.tool('get_symbol_info', filePath=filename(row), line=11, column=25)
    assert symbol['symbolInfo']['declarationFile'] == filename(next_row), symbol
    assert symbol['symbolInfo']['name'] == 'price', symbol
    jump = elapsed(start)
    start = time.perf_counter()
    refs = server.tool('find_usages', symbolFqn=f'bench.{name}.price(int)')
    assert refs['total'] == 1 and refs['items'][0]['filePath'] == filename((row - 1) % size), refs
    return search, jump, elapsed(start)


def update(server, root, size, i):
    row = (i * 43) % size
    path = root / filename(row)
    contents = source(row, size, i)
    start = time.perf_counter()
    path.write_text(contents)
    seen = False
    while not seen:
        assert elapsed(start) < 10000, f'change was not indexed for {path}'
        results = server.tool('search_symbol', q=f'revision{i:06d}', limit=2)
        seen = any(item['filePath'] == filename(row) for item in results['items'])
    rebuild = elapsed(start)
    # Diagnostics must reflect the new syntax error, never the previous clean revision.
    contents = source(row, size, i, broken=True)
    start = time.perf_counter()
    path.write_text(contents)
    while True:
        assert elapsed(start) < 10000, f'no updated diagnostics for {path}'
        try:
            report = server.tool('get_file_problems', filePath=filename(row))
        except ValueError as exc:
            if 'Source changed since indexing' in str(exc):
                continue
            raise
        if report['errors']:
            assert any(e['line'] >= 98 for e in report['errors']), report
            break
    diagnostics = elapsed(start)
    path.write_text(source(row, size, i))
    return rebuild, diagnostics


def main(args):
    if args.files < 2 or args.samples < 1:
        raise ValueError('Need at least two files and one measurement')
    with tempfile.TemporaryDirectory(prefix='rivo-perf-') as temp:
        root, cache = Path(temp, 'src'), Path(temp, 'cache')
        create(root, args.files)
        stats = {'files': args.files, 'lines': args.files * 100, 'samples': args.samples}
        with Server(args.bin, root, cache) as cold:
            stats['startupMs'] = round(cold.startup_ms, 2)
            stats['initialRssBytes'] = cold.rss()['VmRSS']
            start = time.perf_counter()
            meta = cold.tool('index_project')
            stats['coldMs'] = round(elapsed(start), 2)
            assert meta['files'] == meta['parsed'] == args.files and not meta['syntaxErrors'], meta
            stats['index'] = meta
            stats['coldPeakBytes'] = cold.rss()['VmHWM']
        with Server(args.bin, root, cache) as hot:
            start = time.perf_counter()
            meta = hot.tool('index_project')
            stats['warmMs'] = round(elapsed(start), 2)
            assert meta['parsed'] == 0 and meta['loaded'] == args.files, meta
            stats['cacheBytes'] = sum(p.stat().st_size for p in cache.rglob('*') if p.is_file())
            stats['indexedRssBytes'] = hot.rss()['VmRSS']
            queries(hot, args.files, 1)
            times = [queries(hot, args.files, i) for i in range(args.samples)]
            for name, values in zip(('symbolMs', 'jumpMs', 'usagesMs'), zip(*times)):
                stats[name] = estimate(values)
            changes = [update(hot, root, args.files, i + 1) for i in range(args.samples)]
            for name, values in zip(('updateMs', 'diagnosticMs'), zip(*changes)):
                stats[name] = estimate(values)
            stats['workingRssBytes'] = hot.rss()['VmRSS']
            stats['workingPeakBytes'] = hot.rss()['VmHWM']
            if args.idle_seconds:
                stats['idleCpuPercent'] = idle_cpu(hot, args.idle_seconds)
        print(json.dumps(stats, ensure_ascii=False), flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bin', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--files', type=int, default=1000)
    parser.add_argument('--samples', type=int, default=100)
    parser.add_argument('--idle-seconds', type=int, default=5)
    main(parser.parse_args())
