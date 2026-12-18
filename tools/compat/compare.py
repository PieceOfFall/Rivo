"""Compare a local IDEA MCP service to Rivo using the project made by sample.py.

Use an isolated sample only. Raw results include local file paths. Never commit
the comparison directory. Use --port once to capture and omit it for replays.
"""
import argparse
import asyncio
from collections import Counter
from contextlib import nullcontext
from copy import deepcopy
from functools import partial
from tempfile import TemporaryDirectory
import json
import os
import shlex
from pathlib import Path

import httpx
from mcp import ClientSession, StdioServerParameters
from mcp.client.sse import sse_client
from mcp.client.stdio import stdio_client


def _local_httpx(**kwargs):
    return httpx.AsyncClient(**kwargs, trust_env=False)

from cases import cases, edge_cases
import binary_cases
import calls
import navigation
import debug_cases
import directory_cases
import diagnostic_cases
import type_cases
import inspections
import exception_cases
import symbol_cases
import rank_cases
import edit_cases
import launch_cases
import sample
import workflows


async def invoke(client, requests):
    init = await client.initialize()
    print(init.serverInfo.name, init.serverInfo.version, flush=True)
    results = []
    for name, arguments in requests:
        try:
            params = workflows.resolve(arguments, results)
            raw = await asyncio.wait_for(client.call_tool(name, params), timeout=150)
            text = [part.text for part in raw.content if part.type == 'text']
            value = raw.structuredContent
            if value is None:
                value = text[0] if len(text) == 1 else text
            results.append({'error': bool(raw.isError), 'value': value})
        except Exception as ex:
            results.append({'failure': f'{type(ex).__name__}: {str(ex)[:500]}'})
    return results


def save(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def normalize_ids(name, value):
    """Keep every field except ephemeral per-server result handles."""
    normalized = deepcopy(value)
    aliases = {}

    def replace(row, key):
        token = row.get(key) if isinstance(row, dict) else None
        if isinstance(token, str) and token:
            row[key] = aliases.setdefault(token, f'<id-{len(aliases)}>')

    if name == 'get_changelists':
        for row in normalized.get('changeLists', []):
            replace(row, 'id')
    elif name == 'create_changelist':
        replace(normalized, 'id')
    elif name == 'list_database_connections':
        for row in normalized.get('connections', []):
            replace(row, 'id')
    elif name == 'create_database_connection':
        prefix = 'ConnectionId: '
        info = normalized.get('connectionInfo')
        if isinstance(info, str) and info.startswith(prefix) and len(info) > len(prefix):
            normalized['connectionInfo'] = prefix + '<id>'
    elif name == 'execute_run_configuration':
        path = normalized.get('fullOutputPath')
        if isinstance(path, str) and path and Path(path).is_absolute():
            normalized['fullOutputPath'] = '<log>'
    elif name in ('inspect_import_file', 'inspect_import_query'):
        replace(normalized.get('resultSet'), 'resultSetId')
    elif name.startswith('coverage_'):
        replace(normalized, 'runId')
    return normalized


def diagnostic_order(value):
    """Only reorder findings within each file, keeping every duplicate and field."""
    normalized = deepcopy(value)
    for item in [normalized, *normalized.get('items', [])]:
        if not isinstance(item, dict):
            continue
        for key in ('errors', 'problems'):
            if isinstance(item.get(key), list):
                item[key].sort(key=lambda row: json.dumps(row, sort_keys=True))
    return normalized


def classify(name, a, b):
    if 'failure' in a or 'failure' in b:
        return 'client_failure'
    if a['error'] != b['error']:
        return 'status_mismatch'
    left, right = a['value'], b['value']
    if left == right:
        return 'same_error' if a['error'] else 'same_value'
    if a['error']:
        return 'error_mismatch'
    if (name.startswith(('xdebug_', 'jvm_debug_'))
            and debug_cases.stable(left) == debug_cases.stable(right)):
        return 'generated_ids_differ'
    if isinstance(left, dict) and isinstance(right, dict):
        if (name in ('get_file_problems', 'lint_files')
                and diagnostic_order(left) == diagnostic_order(right)):
            return 'item_order_differs'
        if name.startswith('search_') and all(isinstance(r.get('items'), list)
                                             for r in (left, right)):
            def ordered(value):
                return dict(value, items=sorted(value['items'],
                                                key=lambda x: json.dumps(x, sort_keys=True)))
            expected, actual = ordered(left), ordered(right)
            if expected == actual:
                return 'item_order_differs'
            if (str(expected.get('partialResultReason', '')).startswith('The search timed out')
                    and expected.get('more') is True and 'partialResultReason' not in actual
                    and {k: v for k, v in expected.items()
                         if k not in ('more', 'partialResultReason')} == actual):
                return 'reference_timeout_same_items'
        if normalize_ids(name, left) == normalize_ids(name, right):
            return 'generated_ids_differ'
    if name == 'execute_tool' and isinstance(left, str) and isinstance(right, str):
        try:
            if json.loads(left) == json.loads(right):
                return 'json_text_format_differs'
        except ValueError:
            pass
    return 'value_mismatch'


async def main(args):
    root = args.project.resolve(strict=True)
    assert (root / 'src/sample/Greeting.java').is_file(), 'Use the sample.py project'
    suite = edge_cases if args.edges else cases
    workflow = workflows.SUITES.get(args.workflow)
    if workflow:
        suite = workflow.cases
    if args.execution:
        suite = launch_cases.cases
    if args.edits:
        edit_cases.verify(root, fresh=bool(args.port))
        suite = edit_cases.cases
    if args.ranking:
        suite = rank_cases.cases
    if args.names:
        suite = symbol_cases.cases
    if args.hierarchy:
        suite = args.hierarchy.cases
    if args.navigation:
        suite = args.navigation.cases
    if args.jar:
        suite = partial(diagnostic_cases.cases, examples=binary_cases)
    if args.exceptions:
        suite = partial(diagnostic_cases.cases, examples=exception_cases)
    if args.inspection:
        suite = args.inspection.cases
    if args.types:
        suite = partial(diagnostic_cases.cases, examples=type_cases)
    if args.diagnostics:
        suite = diagnostic_cases.cases
    if args.directories:
        suite = directory_cases.cases
    debug = args.debug or args.expressions
    if debug:
        suite = debug_cases.expressions if args.expressions else debug_cases.cases
    requests = [[name, dict(params, projectPath=str(root))] for name, params in suite(root)]
    args.out.mkdir(parents=True, exist_ok=True)
    baseline = args.out / 'idea.json'
    if args.port:
        url = f'http://127.0.0.1:{args.port}/sse'
        async with (sse_client(url, httpx_client_factory=_local_httpx) as (r, w),
                    ClientSession(r, w) as idea):
            expected = await invoke(idea, requests)
        save(baseline, {'requests': requests, 'results': expected})
    else:
        captured = json.loads(baseline.read_text(encoding='utf-8'))
        assert captured['requests'] == requests, 'Different fixture, capture this revision again'
        expected = captured['results']
    # Running code or writing files needs a separate copy. Give Rivo its own
    # pristine fixture, independent of IDEA's temporary run configurations.
    isolated = args.execution or args.edits or debug or workflow
    with TemporaryDirectory() if isolated else nullcontext() as tmp:
        target = root
        rewritten = requests
        if tmp:
            target = Path(tmp).resolve() / 'project'
            sample.create(target)
            if args.execution:
                launch_cases.extend(target)
            if debug:
                debug_cases.extend(target)
            if workflow:
                workflow.extend(target)
                if args.workflow in workflows.KOTLIN_WORKFLOWS:
                    runtime = root / workflows.conversion.STDLIB
                    if runtime.is_file():
                        workflows.conversion.attach_runtime(target, runtime)
                rewritten = rebase(requests, root, target)
        observed = await observe(args, target, rewritten)
        if tmp:
            if args.execution:
                launch_cases.verify(target)
            elif debug:
                debug_cases.verify(target)
            elif args.edits:
                edit_cases.verify(target)
            observed = rebase(observed, target, root)
    save(args.out / 'rivo.json', observed)
    summarize(args, requests, expected, observed)


def rebase(value, src, dest):
    """The two clients have different absolute project directories."""
    if isinstance(value, str):
        return value.replace(str(src), str(dest))
    if isinstance(value, list):
        return [rebase(v, src, dest) for v in value]
    if isinstance(value, dict):
        return {k: rebase(v, src, dest) for k, v in value.items()}
    return value


async def observe(args, root, requests):
    requests = [[name, dict(params, projectPath=str(root))] for name, params in requests]
    env = {k: os.environ[k] for k in ('JAVA_HOME', 'RIVO_JAVA_HOME', 'RIVO_TOOLS_JAVA_HOME',
           'RIVO_KOTLIN_HOME', 'RIVO_VINEFLOWER_JAR', 'RIVO_COVERAGE_AGENT',
           'RIVO_JACOCO_AGENT', 'RIVO_JACOCO_CLI',
           'TMPDIR', 'TEMP', 'TMP', 'RIVO_CACHE_DIR') if k in os.environ}
    # Router calls need the target permission as well as execute_tool itself.
    allowed = {name for name, _ in requests}
    allowed.update(shlex.split(arguments['command'])[0] for name, arguments in requests
                   if name == 'execute_tool')
    params = StdioServerParameters(command=str(args.binary.resolve(strict=True)),
                                   args=['--root', str(root), '--profile', 'development',
                                         '--allow-tools', ','.join(sorted(allowed)),
                                         *(['--allow-shell'] if args.execution else []),
                                         'mcp'], env=env)
    async with stdio_client(params) as (r, w), ClientSession(r, w) as rivo:
        return await invoke(rivo, requests)


def summarize(args, requests, expected, observed):
    summary = Counter()
    diff = []
    for n, ((name, params), a, b) in enumerate(zip(requests, expected, observed, strict=True)):
        state = classify(name, a, b)
        summary[state] += 1
        if not state.startswith('same'):
            diff.append({'n': n, 'name': name, 'status': state,
                         'arguments': params, 'expected': a, 'actual': b})
            print(f'{n:2d}', name, state)
    save(args.out / 'differences.json', diff)
    print(len(requests), 'cases', dict(summary), flush=True)
    if args.check and diff:
        raise SystemExit(1)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('project', type=Path)
    parser.add_argument('out', type=Path)
    parser.add_argument('--binary', type=Path, default=Path('target/debug/rivo'))
    parser.add_argument('--port', type=int, help='Local direct-mode IDEA MCP SSE port')
    suites = parser.add_mutually_exclusive_group()
    workflows.options(suites)
    calls.options(suites)
    navigation.options(suites)
    suites.add_argument('--jar', action='store_true', help='Compare Java 8 binary-only library diagnostics')
    suites.add_argument('--exceptions', action='store_true',
                        help='Compare Java 8 checked exception diagnostics')
    inspections.options(suites)
    suites.add_argument('--types', action='store_true',
                        help='Compare Java 8 assignment and declaration diagnostics')
    suites.add_argument('--diagnostics', action='store_true',
                        help='Compare Java 8 control-flow diagnostics in the --diagnostics sample')
    suites.add_argument('--ranking', action='store_true',
                        help='Compare bounded symbol ordering queries in the --ranking sample')
    suites.add_argument('--names', action='store_true',
                        help='Compare project symbol matches in the --names sample')
    suites.add_argument('--directories', action='store_true',
                        help='Compare file order for initially unseen names in --directories')
    suites.add_argument('--edges', action='store_true', help='Run the additional edge cases')
    suites.add_argument('--debug', action='store_true',
                        help='Run the disposable Java 8 debugger sample with watches and edits')
    suites.add_argument('--expressions', action='store_true',
                        help='Evaluate Java expressions in the --debug sample')
    suites.add_argument('--edits', action='store_true',
                        help='Write files, patches, formats and Java renames in a fresh sample')
    suites.add_argument('--execution', action='store_true',
                        help='Execute Java 8 and Linux commands on the disposable --execution sample')
    parser.add_argument('--check', action='store_true', help='Nonzero exit if any result differs')
    asyncio.run(main(parser.parse_args()))
