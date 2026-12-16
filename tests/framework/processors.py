"""Check real annotation-processor output before and after Rivo rename transactions.

Provide a directory containing the four exact JARs in ARTIFACTS. Only the
temporary fixture copy is edited. No project processors are discovered or run.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

FIXTURES = Path(__file__).parents[1] / 'fixtures' / 'processors'
ARTIFACTS = {
    "lombok-1.18.48.jar": "85477a4655ebb2c074a9099cfb749be454449fee564d4282610df1b85f7c508b",
    "lombok-mapstruct-binding-0.2.0.jar": "92161139f72f620b7c702354f1c997a7e5c485305904e4b4b4a26286843212af",
    "mapstruct-1.6.3.jar": "00b52467f31d482f8673b0b74306f4be0a305cdce31e587bc1b3d7bf779f1dbf",
    "mapstruct-processor-1.6.3.jar": "0305b6e2eee678974cde0c4e87e09d66926290b640173ec3ca5a81dedbc56bff",
}
PROCESSORS = ('lombok.launch.AnnotationProcessorHider$AnnotationProcessor,'
              'org.mapstruct.ap.MappingProcessor')
CASES = {
    "lombok": [("Profile", "mName", "mAlias", 2), ("Account", "isOpen", "isVerified", 3),
               ("Badge", "label", "caption", 5)],
    "mapstruct": [("Location", "town", "cityName", 2), ("View", "city", "locality", 2),
                  ("Person", "name", "firstName", 2)],
}
EXPECTED = {"lombok": "Ada:Lin:true:3", "mapstruct": "Ada:Hangzhou:town"}


def runtime(root, build, cp, java_home):
    build.mkdir()
    javac, java = (java_home / 'bin' / exe for exe in ('javac', 'java'))
    version = subprocess.check_output([javac, '-version'], stderr=subprocess.STDOUT, text=True)
    release = [] if '1.8.' in version else ['--release', '8']
    subprocess.run([javac, *release, '-encoding', 'UTF-8', '-cp', cp, '-processorpath', cp,
                    '-processor', PROCESSORS, '-s', build, '-d', build,
                    *sorted(root.glob('*.java'))], cwd=root, check=True, timeout=90)
    classes = list(build.rglob('*.class'))
    assert classes and all(p.read_bytes()[6:8] == bytes([0, 52]) for p in classes)
    output = subprocess.check_output([java, '-cp', str(build) + os.pathsep + cp, 'model.Entry'],
                                     cwd=root, timeout=30, text=True)
    return output.strip()


def run(args, cp, suite):
    with tempfile.TemporaryDirectory(prefix='rivo-processor-') as tmp:
        root = Path(tmp) / 'work'
        shutil.copytree(FIXTURES / suite, root)

        def call(name, **params):
            env = dict(os.environ, RIVO_JAVA_HOME=str(args.jdk), JAVA_HOME=str(args.jdk))
            command = [args.binary, '--root', root, '--profile', 'development',
                       '--enhanced', 'call', name, json.dumps(params)]
            return json.loads(subprocess.check_output(command, timeout=30, text=True, env=env))

        baseline = runtime(root, Path(tmp) / 'before', cp, args.jdk)
        assert baseline == EXPECTED[suite], baseline
        print(suite, 'Java 8 baseline', baseline, flush=True)
        for owner, old, new, count in CASES[suite]:
            symbol = f'model.{owner}.{old}'
            usages = call('find_usages', symbolFqn=symbol)
            assert usages['total'] == count, (symbol, usages)
            target = dict(pathInProject=owner + '.java', symbolName=old, newName=new)
            before = {p: p.read_bytes() for p in root.glob('*.java')}
            preview = call('rename_refactoring', preview=True, **target)
            assert preview['ok'] and not preview['applied'], preview
            assert preview['affects']['usages'] == count, preview
            assert before == {p: p.read_bytes() for p in root.glob('*.java')}
            applied = call('rename_refactoring', preview=False, **target)
            assert applied['ok'] and applied['applied'], applied
            assert applied['affects'] == preview['affects']
            again = call('find_usages', symbolFqn=f'model.{owner}.{new}')
            assert again['total'] == count, again
            print(symbol, '->', new, applied['affects'], flush=True)
        after = runtime(root, Path(tmp) / 'after', cp, args.jdk)
        assert after == baseline, (baseline, after)
        print(suite, 'compiled and executed after edits', after, flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('jars', type=Path)
    parser.add_argument('--jdk', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--suite', choices=list(CASES))
    opts = parser.parse_args()
    opts.binary = opts.binary.resolve(strict=True)
    opts.jdk = opts.jdk.resolve(strict=True)
    classpath = []
    for file, digest in ARTIFACTS.items():
        path = (opts.jars / file).resolve(strict=True)
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise SystemExit(f'Wrong artifact checksum for {file}')
        classpath.append(str(path))
    for suite_name in [opts.suite] if opts.suite else CASES:
        run(opts, os.pathsep.join(classpath), suite_name)
