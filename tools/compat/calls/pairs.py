"""Short method fragments at the beginning, middle and end of words."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/pairs/ShortNames.java")
PAIRS = ("zx", "zz", "jq", "qj", "qk", "xq", "qv", "kx")


def sample():
    rows = ["package pairs;\n"]
    for i, pair in enumerate(PAIRS):
        left, right = pair
        owner = "Find" + pair.upper() if i % 2 == 0 else f"Owner{i}"
        rows.append(f"class {owner} {{\n")
        for name in [pair, pair.title(), pair.upper()]:
            rows.append(f"    void {name}Start() {{}}\n")
            rows.append(f"    void see{name}Within() {{}}\n")
            rows.append(f"    void finish{name}() {{}}\n")
        rows.append(f"    void {left}one{right.upper()}two() {{}}\n")
        rows.append(f"    void read{left.upper()}one{right.upper()}two() {{}}\n")
        rows.append("}\n")
    return "".join(rows)


def extend(root):
    (root / FILE).parent.mkdir(exist_ok=True)
    (root / FILE).write_text(sample(), encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == sample()
    for i, term in enumerate(PAIRS):
        owner = "Find" + term.upper() if i % 2 == 0 else f"Owner{i}"
        for name in [term, term.title(), term[0] + term[1].upper(), term.upper()]:
            yield ask(name)
            yield ask(f"pairs.{owner}.{name}")
