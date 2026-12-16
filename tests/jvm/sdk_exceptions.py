"""Verify availability and exception diagnostics with an isolated JDK 8 runtime."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


SOURCE = """class Required {
    void sleep() { Thread.sleep(1L); }
    void waitFor() { Thread.sleep(java.time.Duration.ofMillis(10)); }
    void read(java.io.InputStream source) { source.readAllBytes(); }
    void copy(java.io.Reader r, java.io.Writer w) { r.transferTo(w); }
    String text(java.nio.file.Path p) { return java.nio.file.Files.readString(p); }
    long diff(java.nio.file.Path a,java.nio.file.Path b) { return java.nio.file.Files.mismatch(a,b); }
    byte[] old(String s) { return s.getBytes("UTF-8"); }
    byte[] ok(String s) { return s.getBytes(java.nio.charset.StandardCharsets.UTF_8); }
    Object run() {return java.util.Optional.empty().orElseThrow(java.io.IOException::new);}
    void close(java.io.StringWriter w){w.close();}
}
"""

# Preserve the original line numbers even when javac must type-check
# unavailable calls separately from exception flow in well-typed methods.
FIRST_RELEASE = {3: 19, 4: 9, 5: 10, 6: 11, 7: 12}
ERROR = re.compile(r"Required\.java:(\d+):\d+: compiler\.err\.([^:\n]+)(?:: ([^\n]+))?")


def compile_errors(home, root, target, lines):
    command = [home / 'bin/javac', '-XDrawDiagnostics', '-proc:none']
    if target > 8:
        command.extend(['--release', str(target)])
    original = SOURCE.splitlines()
    content = [line if n in lines or n in (1, len(original)) else ''
               for n, line in enumerate(original, 1)]
    (root / 'Required.java').write_text('\n'.join(content) + '\n')
    proc = subprocess.run([*command, 'Required.java'], cwd=root, timeout=45,
                          text=True, capture_output=True)
    assert proc.returncode == 1, (target, proc.stderr)
    errors = [(int(n), key, detail.strip()) for n, key, detail in ERROR.findall(proc.stderr)]
    assert errors and len(errors) == len({n for n, _, _ in errors}), (target, proc.stderr)
    return errors


def expected(args, root, target):
    compiler = args.java8 if target == 8 else args.compiler
    missing = {line for line, level in FIRST_RELEASE.items() if level > target}
    result = {}
    if missing:
        for n, key, _ in compile_errors(compiler, root, target, missing):
            assert key.startswith(('cant.resolve', 'prob.found.req', 'cant.apply.symbol')), (target, n, key)
            result[n] = FIRST_RELEASE[n]
        assert result.keys() == missing, (target, result)
    available = set(range(2, len(SOURCE.splitlines()))) - missing
    for n, key, detail in compile_errors(compiler, root, target, available):
        assert key == 'unreported.exception.need.to.catch.or.throw', (target, n, key, detail)
        result[n] = detail
    # The StandardCharsets overload is legal on every supported JDK.
    assert result.keys() == (available | missing) - {9}, (target, result)
    return result


def verify(args, root):
    isolated = {key: os.environ[key] for key in ('TMP', 'TEMP', 'TMPDIR', 'SystemRoot') if key in os.environ}
    isolated.update(RIVO_JAVA_HOME=str(args.java8), JAVA_HOME=str(args.java8),
                    PATH=str(args.java8 / 'bin'), HOME=str(root), RIVO_CACHE_DIR=str(root / '.cache'))
    cmd = [args.binary, '--root', root, '--enhanced', 'call', 'get_file_problems',
           json.dumps({'filePath': 'Required.java', 'errorsOnly': True})]
    for target in args.releases:
        reference = expected(args, root, target)
        (root / 'Required.java').write_text(SOURCE)
        (root / 'pom.xml').write_text(
            '<project><artifactId>checked</artifactId><properties>'
            f'<maven.compiler.release>{target}</maven.compiler.release></properties></project>')
        findings = json.loads(subprocess.check_output(cmd, env=isolated, timeout=30))['errors']
        actual = {}
        for entry in findings:
            n, description = entry['line'], entry['description']
            assert n not in actual, (target, entry, actual)
            version = re.search(r'requires Java (\d+) or later', description)
            actual[n] = int(version[1]) if version else description.removeprefix('Unhandled exception: ')
        assert reference == actual, (target, reference, actual)
        print(target, 'checked', sum(isinstance(v, str) for v in actual.values()),
              'unavailable', sum(isinstance(v, int) for v in actual.values()), flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--java8', type=Path, required=True)
    parser.add_argument('--compiler', type=Path, required=True, help='JDK 25 home')
    parser.add_argument('--releases', type=int, nargs='+', choices=range(8, 26), default=range(8, 26))
    with tempfile.TemporaryDirectory(prefix='rivo-throws-') as directory:
        verify(parser.parse_args(), Path(directory))
