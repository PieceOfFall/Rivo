"""Measure Java error scans through MCP and verify cache replay over the same files."""
import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from stdio import Server, elapsed


def scan(binary, project, files, cache, case, batch):
    errors, missing = [], []
    start = time.perf_counter()
    with Server(binary, project, cache) as server:
        for offset in range(0, len(files), batch):
            selected = files[offset:offset + batch]
            result = server.tool('lint_files', files=selected, min_severity='error', timeout=150_000)
            if result.get('more') or [f['filePath'] for f in result['items']] != selected:
                raise RuntimeError(f'Incomplete batch starting at {selected[0]}')
            for item in result['items']:
                if item.get('notAnalyzedReason') or item.get('timedOut'):
                    missing.append(item['filePath'])
                for problem in item['problems']:
                    if problem['severity'] != 'ERROR':
                        raise RuntimeError('Unexpected severity')
                    errors.append((item['filePath'], problem['line'], problem['column'],
                                   problem['description']))
        peak = server.rss()['VmHWM']
    record = dict(project=project.name, case=case, files=len(files), skipped=len(missing),
                  errors=len(errors), wallMs=round(elapsed(start), 2), peakRssBytes=peak,
                  affectedFiles=len({row[0] for row in errors}))
    print(json.dumps(record), flush=True)
    if missing:
        raise RuntimeError(f'{len(missing)} files skipped, including {missing[:3]}')
    return errors


def verify(args, cache):
    project = args.root.resolve(strict=True)
    files = sorted(str(p.relative_to(project)) for p in project.rglob('*.java')
                   if p.is_file() and '.git' not in p.parts)
    if not files or (args.files is not None and args.files != len(files)):
        raise RuntimeError(f'Unexpected Java file count {len(files)}')
    cold = scan(args.bin, project, files, cache, 'cold', args.batch)
    warm = scan(args.bin, project, files, cache, 'warm', args.batch)
    if cold != warm:
        raise RuntimeError('Diagnostics changed on cache replay')
    if args.report:
        args.report.write_text(json.dumps(cold, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    if len(cold) > args.max_errors:
        raise SystemExit(f'{len(cold)} errors exceed the limit of {args.max_errors}')


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('root', type=Path, help='Clean project checkout with no generated sources')
    cli.add_argument('--bin', default='target/release/rivo')
    cli.add_argument('--files', type=int, help='Require exactly this many Java files')
    cli.add_argument('--batch', type=int, default=300)
    cli.add_argument('--report', type=Path, help='Save locations and messages locally')
    cli.add_argument('--max-errors', type=int, default=0)
    options = cli.parse_args()
    if not 1 <= options.batch <= 1000:
        cli.error('--batch must be in 1..1000')
    with TemporaryDirectory() as directory:
        verify(options, Path(directory))
