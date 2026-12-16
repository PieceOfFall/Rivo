"""Check both forms of real Boot metadata with RuoYi's actual application entry points."""
import argparse
import os
from pathlib import Path
from shutil import copy2, copytree, ignore_patterns
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from tests.support.cli import read_only as call


def exercise(binary, root, repository, fixture, artifact, boot, jdbc, package, reactor):
    with TemporaryDirectory() as tmp:
        project = root / fixture
        boot_file = f'{artifact}-{boot}.jar'
        repo = repository / 'org/springframework'
        jar = repo / 'boot' / artifact / boot / boot_file
        if reactor:
            os.environ['RIVO_MAVEN_REPO'] = str(repository.resolve(strict=True))
        else:
            project = Path(tmp, fixture)
            copytree(root / fixture, project, ignore=ignore_patterns('.git', 'target', 'node_modules'))
            lib = project / 'lib'
            lib.mkdir(exist_ok=True)
            copy2(jar, lib)
            copy2(repo / 'spring-jdbc' / jdbc / f'spring-jdbc-{jdbc}.jar', lib)
        name = package + '.DataSourceAutoConfiguration'
        legacy = boot.startswith('2.')
        resource = ('META-INF/spring.factories' if legacy else
                    'META-INF/spring/org.springframework.boot.autoconfigure.AutoConfiguration.imports')
        with ZipFile(jar) as z:
            text = z.read(resource).decode()
            assert name in text
        report = call(binary, project, 'trace_spring_autoconfiguration', className=name)
        assert report['total'] == 1, report
        assert report['application'] == 'com.ruoyi.RuoYiApplication', report
        item = report['items'][0]
        assert item['decision'] == 'excluded', item
        entry = item['exclusions'][0]
        assert entry['filePath'].endswith('/RuoYiApplication.java') and entry['line'] == 12, entry
        if reactor:
            assert any(str(jar.resolve()) in r['filePath'] for r in item['origins']), item
        assert any(r['filePath'].endswith(boot_file + '!/' + resource) for r in item['origins']), item
        required = {c['className'] for c in item['conditions']
                    if c['kind'] == 'ConditionalOnClass' and c['status'] == 'matched'}
        assert required == {'javax.sql.DataSource',
                            'org.springframework.jdbc.datasource.embedded.EmbeddedDatabaseType'}, item
        if not legacy:
            assert package + '.DataSourceInitializationAutoConfiguration' in item['before'], item
        print(f'{fixture} {boot} {name} excluded, {len(required)} class conditions matched', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--reactor', action='store_true', help='Require resolution from the unmodified Maven reactor')
    args = parser.parse_args()
    exe = args.binary.resolve(strict=True)
    exercise(exe, args.root, args.repository, 'RuoYi-Java8', 'spring-boot-autoconfigure',
             '2.5.15', '5.3.39', 'org.springframework.boot.autoconfigure.jdbc', args.reactor)
    exercise(exe, args.root, args.repository, 'RuoYi-Vue', 'spring-boot-jdbc',
             '4.1.2', '7.0.10', 'org.springframework.boot.jdbc.autoconfigure', args.reactor)
