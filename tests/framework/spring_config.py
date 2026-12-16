"""Confirm configuration provenance without processing the secret values in Python."""
import argparse
from pathlib import Path

from tests.support.cli import read_only as call


def ruoyi(binary, root):
    key = call(binary, root, 'trace_spring_config', key='user.password.max-retry-count')
    assert key['total'] == 1 and key['valuesIncluded'] is False, key
    item = key['items'][0]
    assert item['definitions'][0]['filePath'].endswith('application.yml'), item
    assert any(r['symbol'].endswith('SysPasswordService.maxRetryCount') for r in item['references']), item
    props = call(binary, root, 'trace_spring_config', symbolFqn='RuoYiConfig')
    assert any(r['key'] == 'ruoyi.profile' and
               any('setProfile(' in ref['symbol'] for ref in r['references']) for r in props['items']), props
    source = call(binary, root, 'trace_spring_config', key='gen.author')['items'][0]
    assert source['definitions'][0]['filePath'].endswith('generator.yml'), source
    assert source['definitions'][0]['source'] == 'PropertySource'
    assert any('GenConfig.setAuthor' in v['symbol'] for v in source['references']), source
    print(root.name, item['key'], 'line', item['definitions'][0]['line'], props['total'],
          'RuoYiConfig properties', flush=True)


def clinic(binary, root):
    out = call(binary, root, 'trace_spring_config', key='spring.datasource.url', profile='postgres')
    assert not out['warnings'] and out['total'] == 1, out
    definitions = out['items'][0]['definitions']
    assert all(d['line'] == 3 and 'value' not in d for d in definitions)
    assert {d['profile']: d['active'] for d in definitions} == {'mysql': False, 'postgres': True}
    print(root.name, 'datasource profiles', len(definitions), 'matched postgres', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    args = parser.parse_args()
    executable = args.binary.resolve(strict=True)
    for case in ('RuoYi-Java8', 'RuoYi-Vue'):
        ruoyi(executable, args.root / case)
    clinic(executable, args.root / 'spring-petclinic')
