"""Cross-check the Java 8 file error set using the selected JDK's javac."""
import argparse
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import binary_cases
import diagnostic_cases
import type_cases
import exception_cases
import sample


def verify(binary, dest, examples):
    root = dest / 'test'
    sample.create(root)
    diagnostic_cases.extend(root, examples)
    sources = [path for path, _ in diagnostic_cases.sources(examples)]
    compiler = Path(os.environ['JAVA_HOME']) / 'bin'
    classes = dest / 'classes'
    classes.mkdir()
    helper = Path(__file__).resolve().parent / 'javac' / 'CompileCases.java'
    subprocess.run([compiler / 'javac', '-proc:none', '-d', classes, helper],
                   check=True, timeout=60)
    classpath = str(classes)
    if examples is binary_cases:
        classpath += os.pathsep + str(binary_cases.attach(root))
    output = subprocess.check_output(
        [compiler / 'java', '-Xmx320m', '-cp', classpath, 'CompileCases', classes,
         *[root / path for path in sources]], text=True, timeout=120)
    expected = set()
    rows = output.splitlines()
    assert len(rows) == len(sources)
    for path, row in zip(sources, rows, strict=True):
        name, status, *details = row.split('\t')
        assert name == path.name and status in ('ok', 'error'), row
        assert (status == 'ok') == (path.stem in examples.CLEAN), row
        if status == 'error':
            assert details, row
            expected.add(str(path))
    request = dict(files=list(map(str, sources)), min_severity='error')
    data = json.loads(subprocess.check_output(
        [binary, '--root', root, 'call', 'lint_files', json.dumps(request)],
        env={**os.environ, 'RIVO_CACHE_DIR': str(dest / 'cache')}, timeout=90))
    assert not data.get('more'), data
    found = set()
    for item in data['items']:
        assert not item.get('notAnalyzedReason') and not item.get('timedOut'), item
        assert item.get('problems') and all(p['severity'] == 'ERROR' for p in item['problems'])
        found.add(item['filePath'])
    print(f'{len(sources)} files. javac rejected {len(expected)}, Rivo rejected {len(found)}.')
    if expected != found:
        print('Missing', sorted(expected - found))
        print('Unexpected', sorted(found - expected))
        raise SystemExit(1)


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--binary', type=Path, default=Path('target/debug/rivo'))
    suite = cli.add_mutually_exclusive_group()
    suite.add_argument('--jar', action='store_true', help='Validate binary-only dependencies')
    suite.add_argument('--exceptions', action='store_true', help='Validate Java checked exceptions')
    suite.add_argument('--types', action='store_true', help='Validate declaration and assignment rules')
    args = cli.parse_args()
    with TemporaryDirectory() as directory:
        verify(args.binary.resolve(strict=True), Path(directory),
               binary_cases if args.jar else
               exception_cases if args.exceptions else type_cases if args.types else diagnostic_cases)
