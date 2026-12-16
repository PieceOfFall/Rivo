"""Verify table, endpoint and parameter evidence without executing a query."""
import argparse
from pathlib import Path

from tests.support.cli import read_only as call


def verify(binary, root):
    controller = 'com.ruoyi.web.controller.system.SysUserController.list(SysUser)'
    trace = call(binary, root, 'trace_sql', symbolFqn=controller, includeEndpoints=True)
    assert trace['total'] == 1 and not trace['warnings'] and not trace['truncated'], trace
    stmt = trace['items'][0]
    assert stmt['symbol'].endswith('SysUserMapper.selectUserList(SysUser)'), stmt
    assert stmt['tables'] == ['sys_dept', 'sys_user'], stmt
    assert stmt['substitutions'] == ['params.dataScope'] and stmt['analysis'] == 'partial'
    assert len(stmt['conditions']) == len(stmt['boundParameters']) == 7, stmt
    assert any(e['path'] == '/system/user/list' for e in stmt['endpoints']), stmt
    reverse = call(binary, root, 'trace_sql', table='sys_user', limit=100)
    assert reverse['total'] == len(reverse['items']) == 29 and not reverse['truncated'], reverse
    assert {s['operation'] for s in reverse['items']} == {'select', 'update', 'insert', 'delete'}
    print(root.name, stmt['tables'], len(stmt['endpoints']), 'routes,', reverse['total'],
          'statements for sys_user', flush=True)


def clinic(binary, root):
    trace = call(binary, root, 'trace_sql', symbolFqn='PetTypeRepository')
    assert trace['total'] == 1, trace
    item = trace['items'][0]
    assert item['operation'] == 'select' and item['entities'] == ['PetType'], item
    assert item['language'] == 'jpql' and 'PetType' not in item['tables']
    assert item['tables'] == ['types'] and item['unresolvedEntities'] == [], item
    reverse = call(binary, root, 'trace_sql', table='types')
    assert reverse['items'][0]['symbol'] == item['symbol'], reverse
    mappings = call(binary, root, 'find_persistence_mappings')
    assert mappings['total'] == 6, mappings
    owner = next(e for e in mappings['items'] if e['table'] == 'owners')
    assert owner['repositories'][0]['name'] == 'OwnerRepository', owner
    lookup = next(m for m in owner['repositories'][0]['derivedQueries']
                  if 'findByLastNameStartingWith(' in m['symbol'])
    assert lookup['predicates'][0]['property'] == 'lastName', lookup
    assert lookup['predicates'][0]['operator'] == 'StartingWith' and not lookup['unresolved']
    assert any(c['id'] and c['declaredBy'].endswith('.BaseEntity') for c in owner['columns'])
    assert any(r['joinColumn'] == 'owner_id' and r['target'].endswith('.Pet')
               for r in owner['relations'])
    print(root.name, item['symbol'], item['entities'], item['tables'], mappings['total'],
          'entities', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    args = parser.parse_args()
    executable = args.binary.resolve(strict=True)
    for case in ['RuoYi-Java8', 'RuoYi-Vue']:
        verify(executable, args.root / case)
    clinic(executable, args.root / 'spring-petclinic')
