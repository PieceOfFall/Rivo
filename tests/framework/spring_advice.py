"""Check static pointcut selection against both RuoYi Spring generations."""
import argparse
from pathlib import Path

from tests.support.cli import read_only as call


def verify(binary, root):
    target = 'com.ruoyi.system.service.impl.SysUserServiceImpl.selectUserList(SysUser)'
    report = call(binary, root, 'trace_http_endpoint', path='/system/user/list',
                  httpMethod='GET', includeAdvice=True)
    assert report['total'] == 1, report
    route = report['items'][0]
    assert not route['truncated'], route
    service = next(t for t in route['interceptors'] if t['target']['symbol'] == target)
    check = next(a for a in service['advice'] if a['method']['name'] == 'doBefore')
    assert 'DataScopeAspect' in check['method']['symbol'] and check['kind'] == 'Before', check
    handler = next(t for t in route['interceptors'] if t['target'] == route['handler'])
    assert any(p['kind'] == 'PreAuthorize' for p in handler['policies']), handler
    reverse = call(binary, root, 'trace_spring_advice', adviceFqn=check['method']['symbol'], limit=100)
    assert any(t['target']['symbol'] == target for t in reverse['items']), reverse
    export = call(binary, root, 'trace_spring_advice',
                  symbolFqn='com.ruoyi.web.controller.system.SysUserController.export')
    kinds = {a['kind'] for a in export['items'][0]['advice'] if 'LogAspect' in a['method']['symbol']}
    assert kinds == {'Before', 'AfterReturning', 'AfterThrowing'}, export
    print(root.name, 'list permission, DataScopeAspect', reverse['total'], 'method candidates,',
          len(kinds), 'logging advices on export,', len(report['unsupportedAdvice']),
          'unsupported declarations', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    for case in ['RuoYi-Java8', 'RuoYi-Vue']:
        verify(binary, args.root / case)
