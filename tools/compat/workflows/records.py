"""Header handling, physical line endings, and irregular delimited rows."""
from .plan import Plan

FILES = {
    'crlf.csv': 'key;name;name\r\n1;café;yes\r\n2;tea;no\r\n',
    'lf.csv': 'key;name;name\n1;café;yes\n2;tea;no\n',
    'labels.txt': 'row;title;cost\r\none; \'café\' ;3.5\r\ntwo;\'multi\r\nline\';missing\r\n',
    'one.txt': 'id;title;price',
    'long.csv': 'id;city\n1;London;UK\n2;Oslo\n3;Rio;BR\n',
    'short.csv': 'id;city\n1\n2;Oslo\n3\n',
    'broken.csv': 'id;city\n1;"London;UK"\n2;"St ""Paul"""\n',
    'unicode.csv': 'id;city\r1;London\r2;Oslo\r',
}


def extend(root):
    for name, text in FILES.items():
        (root / 'resources' / name).write_bytes(text.encode('utf-8'))


def cases(root):
    p = Plan()

    def inspect(name, sep, quote='"', escape='""', **settings):
        fmt = dict(valueSeparator=';', recordSeparator=sep, quote=quote,
                   quoteEscape=escape, nullText='NULL', trimWhitespace=True)
        return p.add('inspect_import_file', sampleRowLimit=10, source=dict(
            filePath=str(root / 'resources' / name), csvFormat=fmt, **settings))

    for name in ['crlf.csv', 'lf.csv', 'unicode.csv', 'one.txt']:
        for sep in ['\r\n', '\n', '\r']:
            for opts in [{}, dict(firstRowIsHeader=True, firstColumnIsHeader=True),
                         dict(firstRowIsHeader=False)]:
                inspect(name, sep, **opts)
    for sep in ['\r\n', '\n']:
        inspect('labels.txt', sep, "'", "''", firstColumnIsHeader=True)
        inspect('labels.txt', sep, "'", "''", firstRowIsHeader=False)
    for name in ['long.csv', 'short.csv', 'broken.csv']:
        for opts in [{}, dict(firstRowIsHeader=False), dict(firstColumnIsHeader=True)]:
            inspect(name, '\n', **opts)
    for quote, escape in [('"', ''), ('', ''), ('"', '\\'), ("'", "''")]:
        inspect('broken.csv', '\n', quote, escape)
    return p
