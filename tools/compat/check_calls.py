"""Audit analyze_calls replays without normalizing tree paths or usage counts."""
import argparse
from collections import Counter
import json
from pathlib import Path
import sys


def alternatives(text):
    """Keep the full display line attached to each signature, even duplicates."""
    if not isinstance(text, str):
        return None
    lines = text.split('\n')
    if not lines[0].startswith('Ambiguous symbolFqn ') or len(lines) < 5 or len(lines) % 2 != 1:
        return None
    items = []
    for display, signature in zip(lines[1::2], lines[2::2], strict=True):
        if not display.startswith('- ') or not signature.startswith('  symbolFqn: '):
            return None
        items.append((display, signature))
    return lines[0], items


def compare(left, right):
    if 'failure' in left or 'failure' in right:
        return 'client'
    if left['error'] != right['error']:
        return 'status'
    if left['value'] == right['value']:
        return 'exact'
    if not left['error']:
        return 'tree'
    expected = alternatives(left['value'])
    observed = alternatives(right['value'])
    if not expected or not observed or expected[0] != observed[0]:
        return 'error_text'
    if Counter(expected[1]) == Counter(observed[1]):
        return 'candidate_order'
    if Counter(x[1] for x in expected[1]) == Counter(x[1] for x in observed[1]):
        return 'candidate_metadata'
    return 'candidate_set'


def summarize(folder, details):
    reference = json.loads((folder / 'idea.json').read_text(encoding='utf-8'))
    observed = json.loads((folder / 'rivo.json').read_text(encoding='utf-8'))
    totals = Counter()
    rows = zip(reference['requests'], reference['results'], observed, strict=True)
    for n, ((name, args), left, right) in enumerate(rows):
        if name == 'analyze_calls':
            state = compare(left, right)
            totals[state] += 1
            if details and state != 'exact':
                print(folder.name, n, state, repr(args.get('symbolFqn')), file=sys.stderr)
    if not totals:
        raise ValueError(f'No analyze_calls requests in {folder}')
    return totals


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('folders', type=Path, nargs='+')
    cli.add_argument('--details', action='store_true', help='Print mismatching requests on stderr')
    cli.add_argument('--require', choices=['exact', 'same-candidates'],
                     help='Fail on any difference except candidate order for same-candidates')
    args = cli.parse_args()
    totals = Counter()
    for folder in args.folders:
        totals.update(summarize(folder, args.details))
    print(json.dumps(totals, sort_keys=True))
    accepted = {'exact'}
    if args.require == 'same-candidates':
        accepted.add('candidate_order')
    if args.require and set(totals) - accepted:
        return 1
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
