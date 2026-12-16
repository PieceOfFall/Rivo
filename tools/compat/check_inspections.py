"""Count exact IDE findings by inspection, preserving duplicates and source paths.

Use after compare.py. This complements the complete response comparison.
File order, missing empty file rows and output order remain in differences.json.
"""
import argparse
from collections import Counter
import json
from pathlib import Path


def findings(requests, results, minimum):
    result = Counter()
    calls = 0
    for (tool, params), response in zip(requests, results, strict=True):
        if tool != 'lint_files' or params.get('min_severity') != minimum:
            continue
        calls += 1
        if response.get('error', True) or response['value'].get('more'):
            raise RuntimeError(f'Incomplete response for {params["files"][0]}')
        for item in response['value']['items']:
            if item.get('timedOut') or item.get('notAnalyzedReason'):
                raise RuntimeError(f'Not analyzed: {item["filePath"]}')
            for problem in item['problems']:
                key = (problem.get('inspectionId', '<compiler>'), item['filePath'],
                       json.dumps(problem, sort_keys=True, ensure_ascii=False))
                result[key] += 1
    if not calls:
        raise RuntimeError(f'No lint_files calls for {minimum}')
    return result


def count(rows):
    rules = Counter()
    for (rule, _, _), occurrences in rows.items():
        rules[rule] += occurrences
    return rules


def summarize(folder, minimum, details):
    reference = json.loads((folder / 'idea.json').read_text(encoding='utf-8'))
    observed = json.loads((folder / 'rivo.json').read_text(encoding='utf-8'))
    expected = findings(reference['requests'], reference['results'], minimum)
    actual = findings(reference['requests'], observed, minimum)
    common = expected & actual
    print(folder.name, 'expected', expected.total(), 'reported', actual.total(),
          'identical', common.total())
    left, right, same = count(expected), count(actual), count(common)
    for key in sorted(left.keys() | right.keys()):
        print(f'  {key} {left[key]} {right[key]} {same[key]}')
    if details:
        for marker, rows in [('-', expected - actual), ('+', actual - expected)]:
            for rule, path, text in sorted(rows.elements()):
                p = json.loads(text)
                print(marker, rule, path, p['line'], p['column'], p['severity'], p['description'])


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('folders', type=Path, nargs='+')
    cli.add_argument('--minimum', default='warning', choices=['warning', 'strong_warning', 'error'])
    cli.add_argument('--details', action='store_true')
    args = cli.parse_args()
    for directory in args.folders:
        summarize(directory, args.minimum, args.details)
