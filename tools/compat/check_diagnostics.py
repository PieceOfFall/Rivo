"""Cross-check the Java 8 file error set using the selected JDK's javac."""
import argparse
import json
import os
import re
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
    javac = compiler / 'javac'
    version = subprocess.check_output([javac, '-version'], stderr=subprocess.STDOUT,
                                      text=True, timeout=30)
    if not re.search(r'(?m)^javac \d+', version):
        raise RuntimeError(f'Unrecognized javac version: {version}')
    classpath = str(classes)
    if examples is binary_cases:
        classpath += os.pathsep + str(binary_cases.attach(root))
    command = [javac, '-J-Xmx320m', '-J-XX:TieredStopAtLevel=1',
               '-proc:none', '-XDrawDiagnostics', '-encoding', 'UTF-8',
               '-classpath', classpath, '-d', classes]
    if not re.search(r'(?m)^javac 1\.8\b', version):
        command += ['--release', '8']

    # Separate compilations keep a failed type check from suppressing flow analysis
    # of the next case. Compiler failures must never count as expected diagnostics.
    expected = set()
    for path in sources:
        result = subprocess.run([*command, root / path], text=True, timeout=30,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        error = re.search(rf'(?m)^{re.escape(path.name)}:\d+:\d+: compiler\.err\.', result.stdout)
        if result.returncode not in (0, 1) or bool(error) != bool(result.returncode):
            raise RuntimeError(f'{path}: javac exit {result.returncode}\n{result.stdout}')
        if (result.returncode == 0) != (path.stem in examples.CLEAN):
            raise AssertionError(f'Unexpected javac result for {path}\n{result.stdout}')
        if error:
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
