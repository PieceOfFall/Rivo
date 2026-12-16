"""Validate generated workflow requests against the pinned IDEA MCP schemas.

No IDE or live database is needed. Use the Python environment for compare.py.
"""
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from jsonschema import Draft202012Validator

import sample
import workflows
from compare import classify


def validated_params(params, replies):
    if isinstance(params, list):
        return [validated_params(x, replies) for x in params]
    if not isinstance(params, dict):
        return params
    if set(params) == {'$result'}:
        index, *keys = params['$result']
        assert 0 <= index < len(replies), f'Invalid step {index}'
        schema = replies[index]
        for key in keys:
            if isinstance(key, int):
                assert key >= 0
                schema = schema['items']
            else:
                schema = schema['properties'][key]
        assert 'string' in schema['type'], f'Expected a handle in {params}'
        return 'validation-id'
    return {k: validated_params(v, replies) for k, v in params.items()}


def validate(protocol, root, mod):
    sample.create(root)
    mod.extend(root)
    replies = []
    for tool, args in mod.cases(root):
        args = dict(args, projectPath=str(root))
        params = validated_params(args, replies)
        Draft202012Validator(protocol['schemas'][tool]).validate(params)
        replies.append(protocol['outputs'].get(tool, {}))
    return len(replies)


def check_handles():
    def reply(**fields):
        return dict(error=False, value=fields)

    ref = {'sessionId': {'$result': [0, 'sessions', 0, 'sessionId']}}
    for token in ('one', 'two'):
        values = [reply(sessions=[dict(sessionId=token)])]
        assert workflows.resolve(ref, values) == {'sessionId': token}
    assert classify('coverage_get_file', reply(runId='a', full=['3']),
                    reply(runId='b', full=['3'])) == 'generated_ids_differ'
    assert classify('coverage_get_file', reply(runId='a', full=['3']),
                    reply(runId='b', full=['4'])) == 'value_mismatch'
    assert classify('create_changelist', reply(name='one', id='a'),
                    reply(name='two', id='b')) == 'value_mismatch'
    assert classify('get_changelists', reply(changeLists=[dict(id='a'), dict(id='b')]),
                    reply(changeLists=[dict(id='c'), dict(id='c')])) == 'value_mismatch'

    status = 'xdebug_get_debugger_status'
    a = reply(activeSessionId='7', sessions=[dict(sessionId='7'), dict(sessionId='8')])
    b = reply(sessions=[dict(sessionId='1'), dict(sessionId='2')], activeSessionId='1')
    assert classify(status, a, b) == 'generated_ids_differ'
    b['value']['activeSessionId'] = '2'
    assert classify(status, a, b) == 'value_mismatch'
    memory = 'jvm_debug_memory_read_fields'

    def fields(handle, value='4'):
        return reply(entries=[dict(handle=handle, label=f'{handle}.count',
                                   fieldPath='count', value=value)])

    assert classify(memory, fields('@10'), fields('@20')) == 'generated_ids_differ'
    assert classify(memory, fields('@10', '@10'), fields('@20', '@20')) == 'value_mismatch'
    mismatched = fields('@30')
    mismatched['value']['entries'][0]['label'] = '@99.count'
    assert classify(memory, fields('@10'), mismatched) == 'value_mismatch'
    objects = 'jvm_debug_memory_get_instances'
    a = reply(instances=[dict(handle='@1'), dict(handle='@2')])
    b = reply(instances=[dict(handle='@3'), dict(handle='@3')])
    assert classify(objects, a, b) == 'value_mismatch'
    classes = 'jvm_debug_memory_class_snapshot'
    a = reply(classes=[dict(typeHandle='a.Box@1')])
    b = reply(classes=[dict(typeHandle='a.Box@2')])
    assert classify(classes, a, b) == 'generated_ids_differ'
    b['value']['classes'][0]['typeHandle'] = 'b.Box@2'
    assert classify(classes, a, b) == 'value_mismatch'


if __name__ == '__main__':
    home = Path(__file__).resolve().parents[2]
    file = home / 'crates/engine/protocol/idea/2026.3.1.json'
    data = json.loads(file.read_text(encoding='utf-8'))
    with TemporaryDirectory() as tmp:
        total = sum(validate(data, Path(tmp) / name, mod)
                    for name, mod in workflows.SUITES.items())
    print(f'{total} requests in {len(workflows.SUITES)} workflows validated')
    check_handles()
