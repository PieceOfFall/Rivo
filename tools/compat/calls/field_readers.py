"""Follow calls through fields, their readers, writers and nested declarations."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path('src/sample/Catalog.java')
SOURCE = Path(__file__).resolve().parents[3] / 'tests/fixtures/navigation/initializers/Catalog.java'


def extend(root):
    (root / FILE).write_bytes(SOURCE.read_bytes())


def cases(root):
    assert (root / FILE).read_bytes() == SOURCE.read_bytes()
    target = 'sample.Origin.number(int)'
    for depth in range(5):
        yield ask(target, depth, 'INCOMING_CALLS')
    for prop, children in [
        ('value', ['nested', 'Catalog()', 'sum()', 'write(int)', 'Reader.from(Catalog)']),
        ('count', ['init', 'Catalog(int)', 'update()', 'getCount()', 'Reader.from(Catalog)']),
    ]:
        for child in [None, *children]:
            for depth in (1, 2):
                name, q = ask(target, depth, 'INCOMING_CALLS')
                path = ['sample.Catalog.' + prop]
                if child:
                    path.append('sample.' + child if child.startswith('Catalog(') else 'sample.Catalog.' + child)
                q.update(treePath=path)
                yield name, q
