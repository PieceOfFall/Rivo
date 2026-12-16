"""Check each refactored invocation against javac bytecode for Java 8 through 25."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


SOURCE = """import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.lang.annotation.*;
@Target(ElementType.TYPE_USE) @interface Present {}
class Calls {
    static <T extends @Present Number & Comparable<? super T>> int limit(T n){return 1;}
    static int limit(Object value){return 2;}
    static int compare(Comparable<?> value){return 3;}
    static int compare(Object value){return 4;}
    static <T extends Comparable<T>> int sortable(T value){return 5;}
    static int sortable(Object value){return 6;}
    static int contents(List<?> values){return 7;}
    static int contents(Collection<?> values){return 8;}
    static int read(String value){return 9;}
    static int read(CharSequence value){return 10;}
    static int size(int[] array){return 11;}
    static int size(Integer value){return 12;}
    static <T> T first(T[] elements){return elements[0];}
    static int calculate(Number n, Collection<Integer> xs, Integer i){
        return limit(1)+limit(i)+limit(n)+limit("s")+limit(new int[3])
            +compare(i)+compare("s")+compare(new StringBuilder())+compare(new StringBuffer())
            +compare(new Object())+compare(n)
            +sortable(new StringBuilder())+sortable(new StringBuffer())+sortable(i)
            +sortable(n)+sortable("s")+sortable(new int[0])
            +contents(xs)+contents(new ArrayList<Integer>())+contents((List<?>)xs)
            +read(null)+read("value")+read(new StringBuilder())
            +size(new int[3])+size(i)+size(first(new int[2][3]));
    }
}
"""

# Select declarations by source text. The compiler determines
# which invocation sites must follow each declaration.
TARGETS = {
    "limit": ("limit(T n)", "java/lang/Number"),
    "compare": ("compare(Comparable<?> value)", "java/lang/Comparable"),
    "sortable": ("sortable(T value)", "java/lang/Comparable"),
    "contents": ("contents(List<?> values)", "java/util/List"),
    "read": ("read(String value)", "java/lang/String"),
    "size": ("size(int[] array)", "[I"),
}


def compile_sites(root, home, release):
    options = ["--release", str(release)] if release != 8 else []
    subprocess.run([home / "bin/javac", "-proc:none", "-Xlint:-options", *options, "Calls.java"],
                   cwd=root, check=True, timeout=45)
    assert int.from_bytes((root / "Calls.class").read_bytes()[6:8], "big") == 44 + release
    code = subprocess.check_output([home / "bin/javap", "-c", "-p", "Calls.class"],
                                   cwd=root, text=True, timeout=30)
    sites = re.findall(r"invokestatic\s+#\d+\s+// Method (\w+):\((\S+)\)I", code)
    assert len(sites) == 26, (release, sites)
    return sites


def verify(args, root):
    isolated = {k: os.environ[k] for k in ("TMP", "TEMP", "TMPDIR", "SystemRoot") if k in os.environ}
    isolated.update(JAVA_HOME=str(args.java8), RIVO_JAVA_HOME=str(args.java8),
                    HOME=str(root), PATH=str(args.java8 / "bin"), RIVO_CACHE_DIR=str(root / ".cache"))
    target = root / "Calls.java"
    for release in args.releases:
        home = args.java8 if release == 8 else args.compiler
        target.write_text(SOURCE)
        (root / "pom.xml").write_text(
            "<project><artifactId>dispatch</artifactId><properties>"
            f"<maven.compiler.release>{release}</maven.compiler.release></properties></project>")
        calls = compile_sites(root, home, release)
        expected = []
        for name, descriptor in calls:
            formal = TARGETS[name][1]
            formal = formal if formal.startswith("[") else f"L{formal};"
            expected.append((name + "Selected" if descriptor == formal else name, descriptor))
        counts = Counter(name for name, _ in expected)
        for name, (context, _) in TARGETS.items():
            renamed = name + "Selected"
            request = dict(pathInProject=target.name, symbolName=name,
                           newName=renamed, contextSnippet=context)
            cmd = [args.binary, "--root", root, "--enhanced", "--profile", "development",
                   "call", "rename_refactoring", json.dumps(request)]
            result = json.loads(subprocess.check_output(cmd, env=isolated, timeout=45))
            assert result.get("applied") and result["affects"]["usages"] == counts[renamed], (
                release, name, counts[renamed], result)
        actual = compile_sites(root, home, release)
        assert actual == expected, (release, list(zip(calls, expected, actual)))
        print(release, "matched", len(expected), "invocations, renamed",
              sum(n for name, n in counts.items() if name.endswith("Selected")), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--java8", type=Path, required=True)
    parser.add_argument("--compiler", type=Path, required=True, help="JDK 25 home")
    parser.add_argument("--releases", type=int, nargs="+", default=range(8, 26))
    with tempfile.TemporaryDirectory(prefix="sdk-dispatch-") as workspace:
        verify(parser.parse_args(), Path(workspace))
