"""Follow one qualified controller parameter and the data written into its returned DTO."""
import argparse
from pathlib import Path

from tests.support.cli import read_only as call


def verify(binary, root):
    controller = 'com.ruoyi.web.controller.system.SysUserController.list(SysUser)'
    mapper = 'com.ruoyi.system.mapper.SysUserMapper.selectUserList(SysUser)'
    outbound = call(binary, root, 'trace_data_flow', symbolFqn=controller, direction='forward',
                    parameter='user')
    assert not outbound['truncated']
    assert any(n['symbol'] == mapper and n['kind'] == 'parameter' for n in outbound['nodes']), outbound
    inbound = call(binary, root, 'trace_data_flow', symbolFqn=controller)
    assert any(n['symbol'] == mapper and n['kind'] == 'return' for n in inbound['nodes']), inbound
    assert any(e['kind'] == 'receiverWrite' and e['filePath'].endswith('BaseController.java')
               for e in inbound['edges']), inbound
    assert not any('SysUserController.export' in str(n['symbol']) for n in inbound['nodes'])
    assert not inbound['truncated']
    print(root.name, 'controller to mapper', len(outbound['nodes']), 'nodes, returned object',
          len(inbound['nodes']), 'nodes, opaque calls', inbound['opaqueCalls'], flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    args = parser.parse_args()
    for case in ['RuoYi-Java8', 'RuoYi-Vue']:
        verify(args.binary.resolve(strict=True), args.root / case)
