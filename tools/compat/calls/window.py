"""Measure how declarations share the IDEA short-name selection window."""
from pathlib import Path

from .constructor_origins import ask

ROOT = Path("src/limits")
# fragment, matching interfaces, matching non-callable fields
SIZES = [
    ("qzk", 0, 0),
    ("qzx", 496, 0),
    ("qzj", 499, 0),
    ("qzf", 500, 0),
    ("qzv", 0, 500),
    ("qzw", 496, 4),
    ("qzz", 498, 1),
]


def examples():
    for key, types, fields in SIZES:
        rows = ["package limits;\n"]
        rows.extend(f"interface T{key}Item{i:03} {{}}\n" for i in range(types))
        rows.append(f"class Service{key.upper()} {{\n")
        rows.extend(f"    int {key}Data{i:03};\n" for i in range(fields))
        rows.extend(f"    void {key}Call{i}() {{}}\n" for i in range(8))
        rows.append("}\n")
        yield key, ROOT / f"Service{key.upper()}.java", "".join(rows)


def extend(root):
    (root / ROOT).mkdir(exist_ok=True)
    for _, file, text in examples():
        (root / file).write_text(text, encoding="utf-8")


def cases(root):
    for key, file, text in examples():
        assert (root / file).read_text(encoding="utf-8") == text
        for term in [key, key.upper(), "limits.Service" + key.upper() + "." + key]:
            yield ask(term)
    for pair in ["zx", "zX", "ZX", "zz", "zZ", "ZZ", "rv", "rV", "RV"]:
        yield ask(pair)


# Change only the position of non-callable members relative to methods.
FIELD_FILE = ROOT / "Ledger.java"
SETS = [
    ("jwx", 496, 0, 8),
    ("jvx", 496, 2, 6),
    ("jux", 496, 4, 4),
    ("jtx", 496, 8, 0),
    ("jsx", 0, 500, 0),
    ("jrx", 500, 0, 0),
]


def field_source():
    rows = ["package limits;\n"]
    for key, types, _, _ in SETS:
        rows.extend(f"interface T{key}Item{i:03} {{}}\n" for i in range(types))
    rows.append("class Ledger {\n")
    for key, _, before, after in SETS:
        rows.extend(f"    int {key}Amount{i:03};\n" for i in range(before))
        rows.extend(f"    int {key}Date{i:03};\n" for i in range(after))
        rows.extend(f"    void {key}Call{i}() {{}}\n" for i in range(8))
    rows.append("}\n")
    return "".join(rows)


def extend_fields(root):
    (root / ROOT).mkdir(exist_ok=True)
    (root / FIELD_FILE).write_text(field_source(), encoding="utf-8")


def fields(root):
    assert (root / FIELD_FILE).read_text(encoding="utf-8") == field_source()
    for key, *_ in SETS:
        for term in [key, key.upper(), "limits.Ledger." + key]:
            yield ask(term)
