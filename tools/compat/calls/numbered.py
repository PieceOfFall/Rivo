"""Repeated initials and digit runs in Java names and owner qualifiers."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/versions/Routes.java")
TERMS = ("0", "1", "2", "3", "10", "11", "12", "13", "21", "23", "01", "02", "101",
         "111", "22", "B", "BB", "BBB", "CC", "Ca", "Cac", "Cach", "Caa")
SOURCE = Path(__file__).resolve().parents[3] / "tests/fixtures/navigation/ordering/Routes.java"


def extend(root):
    path = root / FILE
    path.parent.mkdir(exist_ok=True)
    path.write_bytes(SOURCE.read_bytes())


def cases(root):
    assert (root / FILE).read_bytes() == SOURCE.read_bytes()
    for term in TERMS:
        yield ask("versions.Target" + term + ".hand")
        yield ask("versions.Directory.fetch" + term)
        yield "search_symbol", {"q": "Target" + term, "paths": ["src/versions/"]}
    for term in ("fetch1E", "fetch0E", "fetch12E", "fetch11E", "fetch21E", "fetch3E", "fetchBEE",
                 "fetchCC", "fetchCCount", "fetchBBE"):
        yield ask("versions.Directory." + term)
        yield "search_symbol", {"q": term, "paths": ["src/versions/"]}
