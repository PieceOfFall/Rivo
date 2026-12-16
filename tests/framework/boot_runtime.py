"""Compare Rivo with a separate live Spring container. No network or build scripts."""
import argparse
import os
from pathlib import Path
from shutil import copy2
import subprocess
from tempfile import TemporaryDirectory

from tests.support.cli import read_only as call


def dependencies(legacy):
    framework = '5.3.39' if legacy else '7.0.10'
    boot = '2.5.15' if legacy else '4.1.2'
    for module in ('context', 'expression', 'core', 'beans', 'aop'):
        yield ('org.springframework', 'spring-' + module, framework)
    for artifact in ('spring-boot', 'spring-boot-autoconfigure'):
        yield ('org.springframework.boot', artifact, boot)
    if legacy:
        yield ('org.springframework', 'spring-jcl', framework)
    else:
        yield ('org.jspecify', 'jspecify', '1.0.0')
        yield ('commons-logging', 'commons-logging', '1.3.6')
        for module in ('commons', 'observation'):
            yield ('io.micrometer', 'micrometer-' + module, '1.17.2')


def run(root, binary, repo, jdk, legacy):
    lib = root / 'lib'
    lib.mkdir()
    for group, name, version in dependencies(legacy):
        jar = repo / group.replace('.', '/') / name / version / f'{name}-{version}.jar'
        copy2(jar, lib)
    source = copy2(Path(__file__).parents[1] / 'fixtures/boot/Example.java', root)
    meta = root / 'META-INF'
    (meta / 'spring').mkdir(parents=True)
    classes = ['test.Enabled', 'test.Disabled', 'test.Excluded']
    if legacy:
        (meta / 'spring.factories').write_text(
            'org.springframework.boot.autoconfigure.EnableAutoConfiguration=' + ','.join(classes) + '\n')
    else:
        (meta / 'spring/org.springframework.boot.autoconfigure.AutoConfiguration.imports').write_text(
            '\n'.join(classes) + '\n')
    target = root / 'target/classes'
    target.mkdir(parents=True)
    cp = os.pathsep.join(map(str, [target, root, lib / '*']))
    subprocess.run([jdk / 'bin/javac', '-proc:none', '-cp', cp, '-d', target, source],
                   check=True, cwd=root, timeout=60)
    for flag in ('no', 'yes', None):
        (root / 'application.properties').write_text('' if flag is None else f'sample.enabled={flag}\n')
        response = subprocess.run([jdk / 'bin/java', '-cp', cp, 'test.Example'],
                                  cwd=root, check=True, text=True, stdout=subprocess.PIPE, timeout=60)
        observed = set(response.stdout.splitlines())
        report = call(binary, root, 'trace_spring_autoconfiguration', limit=200, timeout=60000)
        items = {row['className']: row for row in report['items']}
        assert all(name in items for name in classes), list(items)
        decisions = {name: items[name]['decision'] for name in classes}
        assert decisions['test.Excluded'] == 'excluded'
        assert decisions['test.Disabled'] == 'conditionsNotMet'
        assert decisions['test.Enabled'] == ('conditionsNotMet' if flag == 'no' else 'candidate'), items['test.Enabled']
        predicted = {name[5:] + '=' + str(value == 'candidate').lower()
                     for name, value in decisions.items()}
        assert observed == predicted, (observed, predicted, decisions)
        print('Boot', 2 if legacy else 4, flag or 'default', sorted(observed), flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--boot', type=int, required=True, choices=(2, 4))
    args = parser.parse_args()
    home = Path(os.environ['JAVA_HOME'])
    with TemporaryDirectory() as tmp:
        run(Path(tmp), args.binary.resolve(strict=True), args.repository, home, args.boot == 2)
