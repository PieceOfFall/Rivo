"""Check member, constructor and type roots that share the same words."""
from pathlib import Path

from . import candidates

FILE = Path("src/cross/Shipment.java")
SOURCE = """package cross;
class Parcel {
    Parcel() {}
    Parcel(String label) {}
    void label() {}
}
class ParcelFactory {
    void buildParcel() {}
    void buildParcel(String text) {}
    static class Parcel { Parcel() {} }
}
class ProxyParcel {
    void getParcelCode() {}
    void getParcelCode(String label) {}
    void getParcelId() {}
}
class PlainBox {}
class PlainBoxBuilder { void beginPlainBox() {} }
class SingleBox { SingleBox() {} }
class SingleBoxBuilder { void beginSingleBox() {} }
class TypedBox { TypedBox(String s) {} }
class TypedBoxBuilder { void beginTypedBox(String text) {} }
class Shipment {
    Shipment() {}
    void Shipment() {}
    void Shipment(String text) {}
}
class UniqueMark {
    UniqueMark() {}
    UniqueMark(int n) {}
    UniqueMark(String text) {}
}
"""

# Compare full, short, and nested forms, both with and without parameters.
MEMBERS = (
    "cross.Parcel", "cross.ParcelFactory.Parcel", "cross.PlainBox",
    "cross.SingleBox", "cross.TypedBox", "cross.Shipment", "cross.UniqueMark",
    "java.lang.Object", "java.lang.String", "java.util.Date",
    "java.util.HashMap", "java.util.ArrayList", "java.util.concurrent.TimeUnit",
)


def extend(root):
    candidates.extend(root)
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def queries():
    for owner in MEMBERS:
        simple = owner.rsplit(".", 1)[-1]
        for body in [owner, owner + "." + simple]:
            for suffix in ["", "()", "(String)"]:
                yield body + suffix
        yield owner + "#" + simple + "()"
        yield owner + "." + simple + "(java.lang.String)"
    yield from [
        "cross.UniqueMark.UniqueMark(int)", "cross.UniqueMark.UniqueMark(boolean)",
        "cross.UniqueMark.UniqueMark( int )", "cross.UniqueMark.UniqueMark(String text)",
        "cross.Parcel.Parcel(int)", "cross.Parcel.parcel()", "cross.Parcel.PARCEL()",
        "Parcel.Parcel()", "cross.ParcelFactory$Parcel.Parcel()", "cross.Parcel#<init>()",
        "java.lang.Object.object()", "java.lang.Object.<init>()",
        "java.lang.Object#getClass()", "java.util.ArrayList.ArrayList(int)",
        "java.util.Date.Date(long)", "java.lang.String.String(char[])",
    ]


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    return candidates.lookup(root, queries())
