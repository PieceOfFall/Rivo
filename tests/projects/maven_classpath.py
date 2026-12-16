"""Compare per-module compile or test dependencies against a local Maven debug log.

Use an isolated build of a trusted sample. Only classpath entries under the
chosen local repository are read. Do not publish debug logs.
"""
import argparse
import os
from pathlib import Path
import re

from tests.support.cli import read_only as call


def expected(log, repo, scope):
    directory = 'test-classes' if scope == 'test' else 'classes'
    modules = {}
    for line in log.open(encoding='utf-8', errors='replace'):
        match = re.search(r'\(f\) (?:classpathElements|compilePath|testPath|testClasspathElements) = \[(.+)\]', line)
        if not match:
            continue
        paths = [Path(s) for s in match.group(1).split(', ')]
        if paths[0].name != directory or paths[0].parent.name != 'target':
            continue
        module = paths[0].parents[1].name
        modules[module] = {p.relative_to(repo).as_posix() for p in paths
                           if p.suffix == '.jar' and p.is_relative_to(repo)}
    return modules


def archive(item):
    group, artifact = item['name'].split(':')
    version = item['version']
    tail = '-' + item['classifier'] if item['classifier'] else ''
    return f"{group.replace('.', '/')}/{artifact}/{version}/{artifact}-{version}{tail}.jar"


def audit(exe, root, module, reference, scope):
    libraries = call(exe, root, 'analyze_dependencies', module=module, classpath=scope,
                     resolveLibraries=True, timeout=60000, limit=500)['libraries']
    assert libraries['nextOffset'] is None, module
    result = {archive(item) for item in libraries['items']}
    missing, extra = sorted(reference - result), sorted(result - reference)
    print(module, scope, 'Maven', len(reference), 'Rivo', len(result), 'missing', len(missing),
          'extra', len(extra), 'warnings', len(libraries['warnings']), flush=True)
    if missing or extra:
        print('missing', missing[:8], 'extra', extra[:8], flush=True)
        print('first warnings', libraries['warnings'][:5], flush=True)
    return not (missing or extra)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--classpath', choices=['compile', 'test'], default='compile')
    args = parser.parse_args()
    repository = args.repository.resolve(strict=True)
    os.environ['RIVO_MAVEN_REPO'] = str(repository)
    cases = expected(args.log, repository, args.classpath)
    assert cases, 'No compiler classpaths found'
    checks = [audit(args.binary.resolve(strict=True), args.root, name, libs, args.classpath)
              for name, libs in sorted(cases.items())]
    assert len(checks) == 6 and all(checks), 'Expected all six RuoYi Java modules to match'
