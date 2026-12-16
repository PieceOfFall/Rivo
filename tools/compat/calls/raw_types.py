"""Java 8 raw types through generic superclasses and overloads."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/sample/Legacy.java")
SOURCE = Path(__file__).resolve().parents[3] / "tests/fixtures/navigation/generics/Legacy.java"


def extend(root):
    (root / FILE).write_bytes(SOURCE.read_bytes())


def cases(root):
    assert (root / FILE).read_bytes() == SOURCE.read_bytes()
    for method in ["Legacy.implicit", "Legacy.explicit", "Store.copy",
                   "Use.raw", "Use.typed", "Use.number", "Use.inherited",
                   "Use.bounded", "Use.other", "Use.erased", "Use.concrete"]:
        yield ask(f"sample.{method}", 1)
    for method in ["Sink.append(E)", "Store.append(E)", "Modern.append(E)",
                   "Bounded.write(T)", "Bounded.write(String)",
                   "Use.parent(Marker)", "Use.parent(Detail)"]:
        for depth in [1, 2]:
            yield ask(f"sample.{method}", depth, "INCOMING_CALLS")
