"""Verify project summaries and byte-accurate context on the three small samples."""
import argparse
from pathlib import Path

from tests.support.cli import read_only as call


def verify(binary, root):
    data = call(binary, root, 'understand_project')
    clinic = root.name == 'spring-petclinic'
    assert data['system'] == 'Maven' and data['moduleCount'] == (1 if clinic else 7)
    assert data['entryPointCount'] >= 1 and data['httpEndpoints'] > 0
    assert data['languages']['java'] == (50 if clinic else 266)
    assert 'Spring Boot' in [entry['name'] for entry in data['frameworks']]
    target = ('org.springframework.samples.petclinic.owner.Owner.getPet(Integer)'
              if clinic else 'com.ruoyi.web.controller.system.SysUserController.list(SysUser)')
    report = call(binary, root, 'get_smart_context', symbolFqn=target, maxChars=4000, depth=2)
    items = report['snippets']
    assert items[0]['symbol'] == target
    for item in items:
        raw = (root / item['filePath']).read_bytes()
        assert item['text'].encode() == raw[item['startByte']:item['endByte']]
    assert sum(len(item['text']) for item in items) == report['usedChars'] <= 4000
    if clinic:
        assert sum(item['reason'] == 'test' for item in items) == 3
        assert not any('getPet(String' in item['symbol'] for item in items)
    else:
        for owner in ['ISysUserService', 'SysUserServiceImpl', 'SysUserMapper']:
            assert any(item['symbol'].endswith(owner + '.selectUserList(SysUser)') for item in items)
    print(root.name, len(items), 'snippets', report['usedChars'], 'characters', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    args = parser.parse_args()
    for case in ['RuoYi-Java8', 'RuoYi-Vue', 'spring-petclinic']:
        verify(args.binary.resolve(strict=True), args.root / case)
