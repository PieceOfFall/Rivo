"""Compare SDK caller sets across page boundaries in a minimal project."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/check/Marker.java")
SOURCE = "package check; final class Marker {}\n"


def extend(root):
    (root / FILE).parent.mkdir(exist_ok=True, parents=True)
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    # Leave a little room beyond the last observed JDK 8 page.
    for method, pages in [
        ("java.lang.String.trim", 1),
        ("java.lang.Integer.parseInt(String)", 1),
        ("java.lang.String.substring(int)", 2),
        ("java.io.Closeable.close", 2),
        ("java.util.List.get", 3),
        ("java.util.ArrayList.add(E)", 5),
        ("java.io.PrintStream.println(java.lang.String)", 3),
    ]:
        for n in range(pages):
            name, params = ask(method, 1, "INCOMING_CALLS")
            params.update(maxChildren=500, maxNodes=501, childOffset=n * 500)
            yield name, params
