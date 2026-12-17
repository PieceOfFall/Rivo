"""Simple case maps, supplementary characters and mixed Java word boundaries."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/writing/Lexicon.java")
SOURCE = Path(__file__).resolve().parents[3] / "tests/fixtures/navigation/ordering/Lexicon.java"


def extend(root):
    path = root / FILE
    path.parent.mkdir(exist_ok=True)
    path.write_bytes(SOURCE.read_bytes())


def cases(root):
    assert (root / FILE).read_bytes() == SOURCE.read_bytes()
    for q in (
        "s", "S", "st", "Se", "Ss", "STR", "Straß", "Maße", "ss", "SS", "sS", "ß",
        "ẞ", "ße", "ẞe", "Grü", "Gß", "MS", "MßS", "gs", "sArtig", "SA", "ßA",
        "ﬃ", "f", "fi", "I", "i", "In", "in", "İ", "İN", "ı", "ıt", "it",
        "σ", "Σ", "ς", "Στ", "σΤ", "ΣE", "ςE", "TE", "Τέ", "τέ", "ςEnd", "έλ",
        "Ǆ", "ǅ", "ǆ", "Ǆa", "ǅa", "ǆa", "क", "कं", "कच", "नम", "नस्ते", "मस",
        "Ⅷ", "rⅧ", "rⅧC", "rC", "out٨", "o٨٩", "٨٩C", "OC", "o٩", "カト", "カート",
        "ート", "カナト", "読カ", "カ名", "カと", "変名", "東田", "東𠮷", "𠮷", "𠮷田",
        "𐐀", "𐐨", "𐐀a", "𐐨U", "n𠀀", "𠀀I", "nI", "yh", "yhfw", "yhF", "*yh",
        "*yhfw", "YH", "用服", "lexicon.yh", "Lexicon.用服",
    ):
        yield "search_symbol", {"q": q, "paths": ["src/writing/"]}
        if len(q) >= 2 and "." not in q:
            yield ask("writing.Lexicon." + q)
