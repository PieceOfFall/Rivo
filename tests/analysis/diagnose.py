"""Cross-check diagnosis against actual javac and JVM output without a build system."""
import argparse
from pathlib import Path
import os
import subprocess
import tempfile

from tests.support.cli import read_only as call

SOURCE = """package demo;
public class Ratios {
    static int ratio(int n) {
        return 15 / n;
    }
    static int ratio(String input) { return ratio(Integer.parseInt(input)); }
    public static void main(String[] args) {
        try { ratio("0"); }
        catch (RuntimeException ex) { throw new IllegalStateException("secretValue", ex); }
    }
}
"""


def verify(binary, root, home):
    path = root / 'demo/Ratios.java'
    path.parent.mkdir()
    path.write_text(SOURCE)
    compiler = [home / 'bin/javac', '-J-Duser.language=en', '-d', root, path]
    subprocess.run(compiler, cwd=root, check=True, timeout=45)
    output = subprocess.run([home / 'bin/java', '-cp', root, 'demo.Ratios'],
                            cwd=root, capture_output=True, text=True, timeout=45)
    assert output.returncode != 0 and 'secretValue' in output.stderr, output
    report = call(binary, root, 'diagnose_failure', log=output.stderr)
    assert report['exception'] == 'java.lang.ArithmeticException', report
    assert report['primary']['symbol'] == 'demo.Ratios.ratio(int)', report
    assert report['primary']['line'] == 4, report
    assert report['frames'][1]['symbol'] == 'demo.Ratios.ratio(String)', report
    assert 'secretValue' not in str(report), report
    path.write_text(SOURCE.replace('15 / n', 'missing(n)'))
    bad = subprocess.run(compiler, cwd=root, capture_output=True, text=True, timeout=45)
    assert bad.returncode != 0, bad
    (root / 'javac.log').write_text(bad.stderr)
    diagnostics = call(binary, root, 'diagnose_failure', filePath='javac.log')
    assert diagnostics['primary']['line'] == 4 and diagnostics['primary']['column'] == 16, diagnostics
    assert diagnostics['diagnostics'][0]['category'] == 'unresolvedSymbol', diagnostics
    print(home.name, 'ArithmeticException and compiler error both mapped to Ratios.java:4', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--java-home', type=Path, default=Path(os.environ.get('JAVA_HOME', '')))
    config = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='rivo failure ') as tmp:
        verify(config.binary.resolve(strict=True), Path(tmp), config.java_home.resolve(strict=True))
