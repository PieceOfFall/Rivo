"""Compile isolated fixtures against the Java 8 API without annotation processing."""
import subprocess


def compile_sources(args, root, out, sources, libraries=None):
    out.mkdir()
    release = (args.java_home / 'release').read_text()
    target = [] if 'JAVA_VERSION="1.8.' in release else ['--release', '8']
    cp = ['-classpath', libraries] if libraries else []
    subprocess.run([args.java_home / 'bin/javac', '-proc:none', '-encoding', 'UTF-8', *target,
                    *cp, '-d', out, *sources], cwd=root, check=True, timeout=60)
    classes = list(out.rglob('*.class'))
    if not classes or any(p.read_bytes()[:8] != bytes.fromhex('cafebabe00000034') for p in classes):
        raise RuntimeError(f'Expected Java 8 class files in {out}')
    return len(classes)
