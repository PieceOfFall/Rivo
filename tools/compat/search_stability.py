"""Measure ordering variation independently of the fixed compatibility report.

Use an existing --names or --ranking capture and replay, made by compare.py. A resample
only sends locally generated search_symbol queries to a loopback IDEA server.
Saved responses contain local paths. Keep the result directory private.
"""
import argparse
import asyncio
from collections import Counter
import json
from pathlib import Path

import httpx
from mcp import ClientSession
from mcp.client.sse import sse_client

from compare import invoke, save
import rank_cases
import symbol_cases


def encoded(value, sort_items=False):
    if value.get('error', True) or not isinstance(value.get('value'), dict):
        return None
    payload = value.get('value', {})
    if (not isinstance(payload.get('items'), list)
            or payload.get('partialResultReason') is not None):
        return None
    if sort_items:
        items = sorted(payload['items'], key=lambda x: json.dumps(x, sort_keys=True))
        payload = dict(payload, items=items)
    return json.dumps(payload, sort_keys=True, separators=(',', ':'))


def result(captures, local):
    values = [encoded(x) for x in captures]
    if None in values or encoded(local) is None:
        return 'incomplete'
    sets = {encoded(x, True) for x in captures}
    if len(sets) != 1:
        return 'reference_items_vary'
    if encoded(local, True) not in sets:
        return 'items_differ'
    if len(set(values)) == 1:
        return 'same' if values[0] == encoded(local) else 'stable_order_differs'
    return 'seen_order' if encoded(local) in values else 'unseen_order'


def report(baseline, local, run):
    ids = run['indices']
    size = len(ids)
    rows = run['results']
    assert size and len(rows) == run['rounds'] * size and run['rounds'] >= 2
    groups = Counter()
    for pos, i in enumerate(ids):
        alternatives = [baseline['results'][i], *rows[pos::size]]
        category = result(alternatives, local[i])
        groups[category] += 1
        distinct = len({encoded(r) for r in alternatives})
        print(i, category, distinct, repr(baseline['requests'][i][1]['q']))
    print(len(ids), 'queries', run['rounds'], 'extra rounds', dict(groups))


async def main(args):
    root = args.root.resolve(strict=True)
    raw = json.loads((args.out / 'idea.json').read_text(encoding='utf-8'))
    local = json.loads((args.out / 'rivo.json').read_text(encoding='utf-8'))
    suite = rank_cases if args.ranking else symbol_cases
    cases = [[name, dict(inputs, projectPath=str(root))]
             for name, inputs in suite.cases(root)]
    if cases != raw['requests'] or len(cases) != len(local):
        raise ValueError('Capture and replay the same symbol suite before measuring stability')
    path = args.out / 'order_runs.json'
    if args.port:
        ids = args.indices if args.indices is not None else list(range(len(cases)))
        if len(ids) != len(set(ids)) or not all(0 <= i < len(cases) for i in ids):
            raise ValueError('Select unique, zero-based request indices')
        requests = [cases[i] for i in ids]
        if any(name != 'search_symbol' for name, _ in requests):
            raise ValueError('Only symbol queries are allowed')
        url = f'http://127.0.0.1:{args.port}/sse'
        factory = lambda **kwargs: httpx.AsyncClient(**kwargs, trust_env=False)
        async with sse_client(url, httpx_client_factory=factory) as (r, w), ClientSession(r, w) as idea:
            replies = await invoke(idea, requests * args.rounds)
        run = dict(indices=ids, rounds=args.rounds, results=replies)
        save(path, run)
    else:
        run = json.loads(path.read_text(encoding='utf-8'))
    report(raw, local, run)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('out', type=Path)
    parser.add_argument('--ranking', action='store_true')
    parser.add_argument('--indices', type=int, nargs='+')
    parser.add_argument('--rounds', type=int, choices=range(2, 11), default=5)
    parser.add_argument('--port', type=int)
    asyncio.run(main(parser.parse_args()))
