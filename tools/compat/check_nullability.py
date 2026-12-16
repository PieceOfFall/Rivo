"""Compile the inspection probes and check reported risks without starting IDEA.

Supply --classpath only with trusted Java 8 libraries. This runs local code.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import sample
from inspections.java8 import compile_sources
from inspections import (assignment_cases, binary_annotations, contract_cases, getter_cases, guard_cases,
                         library_assertions, null_cases, parameter_cases, result_cases, type_use_cases)


RUNNER = Path(__file__).resolve().parents[2] / 'tests/fixtures/inspections/NullInputRunner.java'
NPE = 'NullPointerException'
OUTCOMES = {
    'returned 0': ['GuardReturn'],
    'threw NullPointerException': ['Argument', 'GuardBad', 'ObjectsCheck', 'OverloadReversed',
                                   'JunitNull', 'AssertJNull', 'AssertJOther'],
    'threw IllegalStateException': ['OverloadString', 'OverloadSupplier', 'OverloadCapture', 'OverloadBoth'],
    'threw IllegalArgumentException': ['OverloadOld', 'NotNullSupplier', 'NotNullString'],
    'threw AssertionFailedError': ['JunitNotNull', 'JunitTrue', 'JunitFalse', 'JunitFully'],
    'threw AssertionError': ['AssertJ', 'AssertJContext', 'AssertJDescription'],
}


def check_libraries(args, root, out, sources):
    # Spring 5 has the guard methods but does not ship Spring 7's annotation.
    # Keep only that annotation and the exercise sources from the fixtures.
    selected = [p for p in sources if p.parent.name == 'nulls' or
                p.as_posix().endswith('org/springframework/lang/Contract.java')]
    compile_sources(args, root, out, [RUNNER, *selected], args.classpath)
    expected = {name: outcome for outcome, names in OUTCOMES.items() for name in names}
    command = [args.java_home / 'bin/java', '-cp', os.pathsep.join((str(out), args.classpath)),
               'nulls.NullInputRunner', *expected]
    proc = subprocess.run(command, cwd=root, check=True, text=True, stdout=subprocess.PIPE, timeout=45)
    if proc.stdout.splitlines() != [f'{name} {outcome}' for name, outcome in expected.items()]:
        raise RuntimeError(f'Unexpected library behavior: {proc.stdout}')
    print(f'Verified {len(expected)} outcomes with supplied libraries')


def warnings(args, root, files, enhanced, suite):
    payload = json.dumps({'files': files, 'min_severity': 'warning', 'timeout': 30000})
    cmd = [args.binary, '--root', root]
    if enhanced:
        cmd.append('--enhanced')
    env = dict(os.environ, RIVO_JAVA_HOME=str(args.java_home), RIVO_CACHE_DIR=str(root.parent / 'cache'))
    output = subprocess.check_output([*cmd, 'call', 'lint_files', payload], env=env, timeout=60)
    result = json.loads(output)
    if result.get('more'):
        raise RuntimeError('Unexpected result truncation')
    rows = {}
    for item in result['items']:
        file = item['filePath']
        if file not in files or file in rows or item.get('timedOut') or item.get('notAnalyzedReason'):
            raise RuntimeError(f'Invalid file result for {file}')
        if any(p['severity'] == 'ERROR' for p in item['problems']):
            raise RuntimeError(f'Unexpected compiler error in {file}')
        rows[file] = item['problems']
    if enhanced and list(rows) != files:
        raise RuntimeError('Enhanced mode did not analyze all files in order')
    if suite is assignment_cases:
        expected = {'UnnecessaryLocalVariable': 34, 'UnusedAssignment': 26,
                    'ParameterCanBeLocal': 1, 'SillyAssignment': 1, 'unused': 15}
        counts = Counter(p.get('inspectionId') for items in rows.values() for p in items)
        if any(counts[key] != count for key, count in expected.items()):
            raise RuntimeError(f'Unexpected assignment diagnostics: {counts}')
    if suite is result_cases:
        # The project contains both ignored pure calls and calls whose
        # mutation, input validation or returned value is used deliberately.
        excluded = set("""
            ObjectsCheck ObjectsHash SystemNanos SystemTime SystemProperty SystemEnv
            ListsSet ListsAdd ListsRemove ListsIterator ListsSort ListsIndex MapsGet
            MapsPut MapsRemove BuilderAppend BuilderDelete BuilderReverse OptionGet
            OptionMap OptionUse StreamVisit LocalConsumed LocalReassigned TryParse
            UserMutation UserStatic
        """.split())
        expected = Counter(set(result_cases.BODIES) - excluded)
        actual = Counter(Path(k).stem for k, items in rows.items() for p in items
                         if p.get('inspectionId') == 'IgnoreResultOfCall')
        if actual != expected:
            raise RuntimeError(f'Expected discarded results {expected - actual}, unexpected {actual - expected}')
    if suite is binary_annotations:
        # Native methods intentionally have no implementation. Only bytecode
        # declarations are available during analysis.
        expected = {
            'ConstantValue': 'Known ArrayRequired',
            'DataFlowIssue': ('AcceptFirst AcceptNullable AcceptOverload AcceptRuntime Possible '
                              'Runtime CheckReverse FromNull Identity PredicateReverse PresenceNull '
                              'SpringFails Array PassArray TypeArgument TypeResult'),
            'IgnoreResultOfCall': 'ClassReturn Pure Return',
            'Deprecation': ('Old OldGeneric OldVarargs OldClass OldField OldMultiple OldNew OldNoArgs'),
            'InstantiationOfUtilityClass': 'OldNew',
        }
        if enhanced:
            expected['DataFlowIssue'] += ' Components Rows Cells'
        for rule, names in expected.items():
            actual = Counter(Path(k).stem for k, items in rows.items() for p in items
                             if p.get('inspectionId') == rule)
            want = Counter(names.split())
            if actual != want:
                raise RuntimeError(f'{rule} missing {want - actual}, unexpected {actual - want}')
    if suite is library_assertions:
        ignored = [file for file, items in rows.items() for p in items
                   if p.get('inspectionId') == 'IgnoreResultOfCall']
        if ignored:
            raise RuntimeError(f'Unexpected ignored result on a compiled assertion: {ignored}')
    flow = {Path(k).stem: [(p['line'], p['description']) for p in items
                          if p.get('inspectionId') == 'DataFlowIssue']
            for k, items in rows.items()}
    return {k: v for k, v in flow.items() if v}


def check_risk(args, root, out, rows, name, line, inputs):
    proc = subprocess.run([args.java_home / 'bin/java', '-cp', out, 'nulls.' + name, *inputs],
                          cwd=root, text=True, capture_output=True, timeout=15)
    if (not proc.returncode or 'java.lang.' + NPE not in proc.stderr
            or f'nulls.{name}.run({name}.java:{line})' not in proc.stderr
            or not any(n == line and NPE in message for n, message in rows.get(name, []))):
        raise RuntimeError(f'{name} no longer reproduces the diagnostic at line {line}')
    ok = subprocess.run([args.java_home / 'bin/java', '-cp', out, 'nulls.' + name, 'ok'],
                        cwd=root, text=True, capture_output=True, timeout=15)
    if ok.returncode != 2 or ok.stderr:
        raise RuntimeError(f'{name} failed its non-null control')


def check_getters(args, root, out, strict, enhanced):
    expected = set(('Argument Cleared ClearedAlias DifferentRead KnownNull Lazy LoopClear '
                    'MismatchedIndex OneBranch OtherIndex OtherObject PureIndex Reassign '
                    'SideEffects TwoReads Unguarded Unrelated Volatile WithIndex').split())
    for rows in (strict, enhanced):
        if rows.keys() != expected or any(len(v) != 1 for v in rows.values()):
            raise RuntimeError(f'Inconsistent repeated getter analysis: {rows}')
        if 'will produce' not in rows['KnownNull'][0][1]:
            raise RuntimeError('Null branch was treated as uncertain')
    # Validate the dereference itself. A non-zero exit alone can also be a
    # normal return from run(), a linkage failure or a compilation error.
    java = [args.java_home / 'bin/java', '-ea', '-cp', out]
    failures = {
        'Unguarded': [], 'KnownNull': [], 'OneBranch': [], 'TwoReads': [], 'LoopClear': [''],
        **{n: ['ok'] for n in ('Argument', 'Cleared', 'ClearedAlias', 'OtherObject', 'OtherIndex',
                                'Reassign', 'SideEffects', 'MismatchedIndex')},
    }
    for name, inputs in failures.items():
        run = subprocess.run([*java, 'nulls.' + name, *inputs], cwd=root, timeout=15,
                             text=True, capture_output=True)
        line, message = strict[name][0]
        frame = f'nulls.{name}.run({name}.java:{line})'
        if not run.returncode or frame not in run.stderr or NPE not in run.stderr or NPE not in message:
            raise RuntimeError(f'Expected a reported failure at {frame}: {run.stderr}')
    for name in ('Field', 'GuardTernary', 'FinalCleared', 'Alias', 'Pure', 'Required'):
        run = subprocess.run([*java, 'nulls.' + name, 'ok'], cwd=root, timeout=15, capture_output=True)
        if run.returncode != 2 or run.stderr:
            raise RuntimeError(f'Non-null control failed for {name}')
    print(f'Verified {len(failures)} JVM failures and six safe controls for repeated reads')


def verify(args, suite):
    with TemporaryDirectory() as tmp:
        base = Path(tmp)
        root, out = base / 'project', base / 'classes'
        sample.create(root)
        libraries = None
        if suite is library_assertions:
            libraries = args.classpath
            suite.extend(root, libraries, reference=False)
        elif suite is binary_annotations:
            libraries = suite.extend(root, args.java_home)
        else:
            suite.extend(root)
        sources = sorted(p for sub in ('nulls', 'org', 'flow')
                         for p in (root / 'src' / sub).rglob('*.java'))
        if suite is assignment_cases:
            sources.append(RUNNER.with_name('AssignmentRunner.java'))
        count = compile_sources(args, root, out, sources, libraries)
        if suite is assignment_cases:
            subprocess.run([args.java_home / 'bin/java', '-cp', out, 'nulls.AssignmentRunner'],
                           cwd=root, check=True, timeout=15)
        files = [f'src/nulls/{name}.java' for name in suite.BODIES]
        strict = warnings(args, root, files, False, suite)
        extra = warnings(args, root, files, True, suite)
        if suite is null_cases:
            check_risk(args, root, out, strict, 'MaybeCopy', 11, ['x', 'y'])
        if suite is getter_cases:
            check_getters(args, root, out, strict, extra)
        if suite is guard_cases:
            for name in ['AliasUnknown', 'CatchNull']:
                check_risk(args, root, out, strict, name, 9, [])
        if suite is type_use_cases:
            if ('ArrayLength' not in strict or 'ElementsLoad' in strict or 'ElementsLoad' not in extra
                    or 'LocalMutated' in extra or 'LocalTwo' not in extra):
                raise RuntimeError('Array and element type paths disagree')
        if suite is library_assertions:
            for rows in (strict, extra):
                for name in ('OverloadString', 'OverloadSupplier', 'OverloadOld', 'NotNullSupplier',
                             'AssertJ', 'AssertJContext', 'AssertJDescription', 'JunitTrue'):
                    if name in rows:
                        raise RuntimeError(f'Unexpected null warning after {name}: {rows[name]}')
                for name in ('OverloadReversed', 'AssertJNull', 'AssertJReset'):
                    if not any('will produce' in message for _, message in rows.get(name, [])):
                        raise RuntimeError(f'Missing definite null warning for {name}')
                for name in ('AssertJCondition', 'AssertJOther', 'AssertJMaybe'):
                    if not any('may produce' in message for _, message in rows.get(name, [])):
                        raise RuntimeError(f'Missing potential null warning for {name}')
        if suite is parameter_cases:
            if ('Argument' not in strict or 'OverloadSupplier' in strict or 'JunitNotNull' in strict
                    or 'AssertJContext' in extra or 'AssertJOther' not in extra):
                raise RuntimeError('Assertion flow disagrees with the fixture')
            if args.classpath:
                check_libraries(args, root, base / 'real', sources)
        print(f'{suite.__name__}: {len(files)} files, {count} Java 8 classes, both profiles checked')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--java-home', type=Path, default=os.environ.get('JAVA_HOME'))
    parser.add_argument('--classpath', help='Trusted classpath for real assertion libraries')
    args = parser.parse_args()
    if not args.java_home:
        parser.error('Specify --java-home or set JAVA_HOME')
    args.java_home = args.java_home.resolve(strict=True)
    args.binary = args.binary.resolve(strict=True)
    if args.classpath:
        jars = [Path(p).resolve(strict=True) for p in args.classpath.split(os.pathsep)]
        if any(not jar.is_file() for jar in jars):
            parser.error('Expected regular JAR files on the classpath')
        args.classpath = os.pathsep.join(map(str, jars))
    for suite in (null_cases, guard_cases, getter_cases, contract_cases, type_use_cases, parameter_cases,
                  assignment_cases, result_cases, binary_annotations):
        verify(args, suite)
    if args.classpath:
        verify(args, library_assertions)


if __name__ == '__main__':
    main()
