"""Move types around a method in the second name-provider window."""
from pathlib import Path

from tempfile import TemporaryDirectory
from zipfile import ZipFile

from javac.fixture import attach
from .constructor_origins import ask

FILE = Path("src/capacity/Handlers.java")
# 250 declarations in the class provider. In the symbol provider the
# number preceding the methods depends on the spelling of each type.
LAYOUTS = [
    ("evalqs", 248, 2, 0),
    ("evalqz", 242, 8, 3),
    ("evalqj", 230, 20, 7),
    ("evalqw", 250, 0, 0),
    ("evalqp", 0, 250, 2),
]


ARCHIVES = [("checkqs", 248, 2, 0), ("checkqz", 242, 8, 3), ("checkqp", 0, 250, 2)]


def interfaces(layouts):
    for key, early, late, _ in layouts:
        for word, count in (("Ahead", early), ("Tail", late)):
            for i in range(count):
                yield f"interface {key}{word}{i:03} {{}}\n"


def source():
    rows = ["package capacity;\n"]
    methods = []
    rows.extend(interfaces(LAYOUTS))
    for key, _, _, fields in LAYOUTS + ARCHIVES:
        methods.extend(f"    int {key}Balance{i};\n" for i in range(fields))
        methods.extend(f"    void {key}Call{i}() {{}}\n" for i in range(8))
    rows.extend(["class Handlers {\n", *methods, "}\n"])
    return "".join(rows)


def extend(root):
    path = root / FILE
    path.parent.mkdir(exist_ok=True)
    path.write_text(source(), encoding="utf-8")
    with TemporaryDirectory() as tmp:
        src = Path(tmp, "Quota.java")
        src.write_text("package archive;\n" + "".join(interfaces(ARCHIVES)), encoding="utf-8")
        attach(root, [src])


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == source()
    with ZipFile(root / "lib/annotated.jar") as jar:
        assert len(jar.namelist()) == sum(a + b for _, a, b, _ in ARCHIVES)
    for key, *_ in LAYOUTS + ARCHIVES:
        for term in [key, key.upper(), "capacity.Handlers." + key, key + "C"]:
            yield ask(term)
