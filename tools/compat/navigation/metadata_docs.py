"""Java 8 constant fields, nested type uses and documented annotations."""
from pathlib import Path
from javac import fixture

FIXTURE = Path(__file__).resolve().parents[3] / 'tests/fixtures/navigation/annotations'
FILE = Path('src/sample/Metadata.java')
FIELDS = 'READY MASK SMALL COUNT OFFSET LETTER LINE RATE UNIT INFINITE INVALID TEXT SYMBOL VARIABLE SIZE TITLE'
CALLS = ['hello()', 'label("x")', 'many("x")', 'hidden()', 'old()', 'arrays()', 'nested()',
         'wildcard(null)', 'varargs("x")', 'twice(1)', 'twice(0.2)']


def source():
    lines = ['package sample;', 'import lib.Service;', 'import lib.Values;',
             'class Metadata {', '    void run() {', '        Service svc = new Service();']
    for field in FIELDS.split():
        lines.append(f'        System.out.println(Values.{field});')
    for call in CALLS:
        receiver = 'Service' if call.startswith('twice') else 'svc'
        lines.append(f'        {receiver}.{call};')
    lines.extend(['    }', '}', ''])
    return '\n'.join(lines)


def extend(root, *, hidden=False):
    sources = sorted(FIXTURE.rglob('*.java'))
    if hidden:
        sources.append(FIXTURE.parents[1] / 'inspections/contracts/org/jetbrains/annotations/Contract.java')
    fixture.attach(root, sources)
    (root / FILE).write_text(source(), encoding='utf-8')


def cases(root):
    assert (root / FILE).read_text(encoding='utf-8') == source()
    for line, text in enumerate(source().splitlines(), 1):
        if line in (2, 3):
            column = text.index('lib.') + 5
        elif line == 6:
            column = text.rindex('Service') + 1
        elif 'Values.' in text:
            column = text.index('Values.') + 8
        elif 'svc.' in text or 'Service.' in text:
            column = text.index('.') + 2
        else:
            continue
        yield 'get_symbol_info', dict(filePath=str(FILE), line=line, column=column)


class Hidden:
    """The same Java 8 library with an undocumented Contract annotation in the classpath."""

    @staticmethod
    def extend(root):
        extend(root, hidden=True)

    cases = staticmethod(cases)
