"""Compare release checks without a tools JDK against javac for 8 through 25."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


# Ordinary Java 8 syntax. The tested API level is independent of the parser.
SOURCE = """import java.util.List;
import java.io.ByteArrayOutputStream;
import java.nio.charset.Charset;
import java.util.stream.Stream;
class Releases {
    Object list() { return List.of(1); }
    String cs(ByteArrayOutputStream buf, Charset charset) { return buf.toString(charset); }
    String strip(String value) { return value.strip(); }
    String indent(String value) { return value.indent(1); }
    Object stream(Stream<String> s) { return s.toList(); }
    Object hex() { return java.util.HexFormat.of(); }
    Object maps() { return java.util.HashMap.newHashMap(1); }
    Object threads() { return Thread.ofVirtual(); }
    Object classfile() { return java.lang.classfile.ClassFile.of(); }
    Object scoped() { return java.lang.ScopedValue.newInstance(); }
    Object inherited(java.util.ArrayList<String> list) { return list.reversed(); }
    boolean reflected(java.lang.reflect.Field field) { return field.trySetAccessible(); }
    String legacy(ByteArrayOutputStream buf) throws Exception { return buf.toString("UTF-8"); }
    String ok(String value) { return value.trim(); }
    void accessible(java.lang.reflect.Field f, java.lang.reflect.Method m) {
        f.setAccessible(true);
        m.setAccessible(false);
    }
}
"""


def verify(args, root):
    source = root / "Releases.java"
    source.write_text(SOURCE)
    isolated = {key: os.environ[key] for key in ("TMP", "TEMP", "TMPDIR", "SystemRoot") if key in os.environ}
    isolated.update(RIVO_JAVA_HOME=str(args.java8), JAVA_HOME=str(args.java8),
                    PATH=str(args.java8 / "bin"), HOME=str(root), RIVO_CACHE_DIR=str(root / ".cache"))
    failures = []
    for target in range(8, 26):
        command = [(args.java8 if target == 8 else args.compiler) / "bin/javac"]
        if target > 8:
            command.extend(["--release", str(target)])
        proc = subprocess.run([*command, "-XDrawDiagnostics", "-proc:none", source.name],
                              cwd=root, timeout=45, capture_output=True, text=True)
        lines = {int(n) for n in re.findall(r"Releases\.java:(\d+):\d+: compiler\.err", proc.stderr)}
        assert proc.returncode == int(bool(lines)), (target, proc.stderr)
        assert (target == 25) == (not lines), (target, proc.stderr)
        (root / "pom.xml").write_text(
            "<project><artifactId>target</artifactId><properties>"
            f"<java.version>{target}</java.version></properties></project>")
        cmd = [args.binary, "--root", root, "--enhanced", "call", "get_file_problems",
               json.dumps({"filePath": source.name})]
        findings = json.loads(subprocess.check_output(cmd, env=isolated, timeout=30))["errors"]
        actual = {p["line"] for p in findings if "requires Java" in p["description"]}
        if actual != lines or len(findings) != len(lines):
            failures.append((target, sorted(lines), sorted(actual), findings))
        print(target, "javac", sorted(lines), "Rivo", sorted(actual), flush=True)
    assert not failures, failures[:1]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--java8", type=Path, required=True)
    parser.add_argument("--compiler", type=Path, required=True, help="JDK 25 home")
    with tempfile.TemporaryDirectory(prefix="api-releases-") as tmp:
        verify(parser.parse_args(), Path(tmp))
