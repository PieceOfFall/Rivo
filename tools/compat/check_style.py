"""Compile Java 8 inspection controls and replay lint_files in both modes.

No fixture is executed. Some deliberately contain non-terminating loops.
Use check_inspections.py for exact comparison against a recorded IDEA run.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import sample
from inspections import SUITES
from inspections.java8 import compile_sources


MONITOR = 'SynchronizationOnLocalVariableOrMethodParameter'
SWITCH = 'SwitchStatementWithTooFewBranches'
EMPTY = 'EmptyStatementBody'
INVARIANT = 'LoopConditionNotUpdatedInsideLoop'
COUNT = 'SizeReplaceableByIsEmpty'
SIMPLIFY = 'StringOperationCanBeSimplified'
# Small, independently reproducible regression gates. Full response comparison
# additionally checks source positions, messages, duplicate rows and ordering.
DISCARDED = 'IgnoreResultOfCall'
WRITES = 'WriteOnlyObject'
REDUNDANT = 'RedundantOperationOnEmptyContainer'
BALANCE = 'MismatchedCollectionQueryUpdate'
LOGPOINT = 'JavaPrintToLogpoint'
EXPECTED = {
    'results': {DISCARDED: 61, WRITES: 6, 'RedundantCast': 2},
    'discarded-chains': {DISCARDED: 13, WRITES: 2},
    'return-contracts': {DISCARDED: 49},
    'write-only': {WRITES: 33, DISCARDED: 5, REDUNDANT: 9, BALANCE: 1, LOGPOINT: 4},
    'empty-containers': {REDUNDANT: 39, BALANCE: 14, WRITES: 35, DISCARDED: 20,
                         'DataFlowIssue': 2, 'ConstantValue': 3, LOGPOINT: 2},
    'container-flow': {REDUNDANT: 32, BALANCE: 46, DISCARDED: 16,
                       'DataFlowIssue': 6, 'ConstantValue': 3, LOGPOINT: 10},
    'collection-usage': {REDUNDANT: 19, BALANCE: 39, DISCARDED: 13,
                         'DataFlowIssue': 3, 'ConstantValue': 5, LOGPOINT: 17},
    'logpoints': {LOGPOINT: 11, 'ImplicitArrayToString': 2, 'unused': 1},
    'logpoint-contexts': {LOGPOINT: 33, 'ConfusingMainMethod': 8, 'UnnecessaryReturn': 6,
                          'ImplicitArrayToString': 1, 'unused': 24},
    'entry-signatures': {'ConfusingMainMethod': 17, 'UnnecessaryReturn': 19,
                         'ReturnFromFinallyBlock': 1, 'ImplicitArrayToString': 15, 'unused': 59},
    'member-checks': {'UnnecessaryReturn': 3, 'unused': 90},
    'construction': {'ImplicitArrayToString': 1, 'unused': 58},
    'assertion-results': {DISCARDED: 34},
    'casts': {'RedundantCast': 32},
    'cast-contexts': {'RedundantCast': 30, 'AccessStaticViaInstance': 6},
    'style': {MONITOR: 11, 'NonAsciiCharacters': 18, 'CStyleArrayDeclaration': 10,
              'DuplicateCondition': 10, SWITCH: 8},
    'declaration-edges': {'RedundantCast': 1, MONITOR: 7, 'NonAsciiCharacters': 34,
                          'CStyleArrayDeclaration': 7, SWITCH: 6},
    'control': {MONITOR: 9, 'DuplicateCondition': 40, 'LoopStatementsThatDontLoop': 7,
                INVARIANT: 2, EMPTY: 3, 'ConstantValue': 22, 'StringEquality': 1},
    'statements': {EMPTY: 22, INVARIANT: 9, 'UnnecessaryContinue': 4,
                   'UnnecessaryLabelOnBreakStatement': 2, 'EmptySynchronizedStatement': 2,
                   'DefaultNotLastCaseInSwitch': 4, SWITCH: 2, 'InfiniteLoopStatement': 1},
    'loops': {EMPTY: 3, INVARIANT: 9, 'UnnecessarySemicolon': 5,
              'UnnecessaryLabelOnContinueStatement': 2, 'InfiniteLoopStatement': 4},
    'strings': {COUNT: 26, SIMPLIFY: 8, 'ReplaceAllNonRegex': 5, 'ReplaceAllDot': 1},
    'string-edges': {'RedundantCast': 2, COUNT: 17, SIMPLIFY: 7, 'ReplaceAllNonRegex': 9, 'ReplaceAllDot': 1,
                     'StringEquality': 4, 'StringEqualsEmptyString': 1, 'EqualsWithItself': 1},
}


def inspect(args, root, suite, name, enhanced):
    files = [options['filePath'] for method, options in suite.cases(root)
             if method == 'get_file_problems']
    if not files or len(files) != len(suite.BODIES):
        raise RuntimeError(f'Incomplete {name} fixture')
    payload = json.dumps(dict(files=files, min_severity='warning', timeout=30000))
    cmd = [args.binary, '--root', root]
    if enhanced:
        cmd.append('--enhanced')
    env = dict(os.environ, RIVO_JAVA_HOME=str(args.java_home), RIVO_CACHE_DIR=str(root.parent / 'cache'))
    out = subprocess.check_output([*cmd, 'call', 'lint_files', payload], env=env, timeout=60)
    result = json.loads(out)
    seen, counts = [], Counter()
    for item in result['items']:
        path = item['filePath']
        if path in seen or path not in files or item.get('timedOut') or item.get('notAnalyzedReason'):
            raise RuntimeError(f'Unexpected file result: {path}')
        seen.append(path)
        for problem in item['problems']:
            if problem['severity'] == 'ERROR':
                raise RuntimeError(f'Unexpected error in javac-valid {path}: {problem["description"]}')
            counts[problem.get('inspectionId')] += 1
    if result.get('more') or (enhanced and seen != files):
        raise RuntimeError(f'Incomplete {name} responses')
    checks = EXPECTED[name].copy()
    if enhanced and name == 'string-edges':
        # IDEA also suggests an isEmpty method returning int. See SizeWrongReturn.
        checks[COUNT] -= 1
    if enhanced:
        # Only explicit annotation and verified implementation contracts apply.
        checks.update({
            'discarded-chains': {DISCARDED: 6},
            'return-contracts': {DISCARDED: 14},
            'assertion-results': {DISCARDED: 9},
        }.get(name, {}))
    wrong = {k: (v, counts[k]) for k, v in checks.items() if counts[k] != v}
    if wrong:
        raise RuntimeError(f'{name}, enhanced={enhanced}, expected/actual: {wrong}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--java-home', type=Path, default=os.environ.get('JAVA_HOME'))
    parser.add_argument('--suite', action='append', choices=EXPECTED)
    args = parser.parse_args()
    if not args.java_home:
        parser.error('Specify --java-home or set JAVA_HOME')
    args.java_home = args.java_home.resolve(strict=True)
    args.binary = args.binary.resolve(strict=True)
    for name in args.suite or EXPECTED:
        with TemporaryDirectory() as tmp:
            root = Path(tmp) / 'project'
            sample.create(root)
            suite = SUITES[name]
            initial = set((root / 'src').rglob('*.java'))
            suite.extend(root)
            sources = sorted(set((root / 'src').rglob('*.java')) - initial)
            count = compile_sources(args, root, Path(tmp) / 'classes', sources)
            for enhanced in (False, True):
                inspect(args, root, suite, name, enhanced)
            print(f'{name}: {len(suite.BODIES)} controls, {count} Java 8 classes, both modes passed')


if __name__ == '__main__':
    main()
