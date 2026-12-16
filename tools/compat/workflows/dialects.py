"""Delimited file inspection without a live database or any database writes."""
from .plan import Plan


def extend(root):
    files = {
        'addresses.csv': 'id,city\n1,Boston\n2,Québec\n',
        'addresses.txt': 'id;city\r\n1;Boston\r\n2;Québec\r\n',
        'quotes.csv': 'id,city\n1,"London, UK"\n2,"Saint ""Paul"""\n',
        'pipes.txt': 'id||city\n1||Boston\n2||Québec\n',
        'single.txt': 'city\nBoston\nQuébec\n',
        'blanks.csv': 'id,city\n1,  Boston \n2,NA\n',
        'letters.txt': 'city\n"escaped""quote"\n""\n',
    }
    for name, text in files.items():
        (root / 'resources' / name).write_bytes(text.encode('utf-8'))


def cases(root):
    p = Plan()

    def inspect(name='addresses.csv', dialect=None, **other):
        fmt = dict(valueSeparator=',', recordSeparator='\n', quote='"',
                   quoteEscape='""', nullText='NA', trimWhitespace=True)
        fmt.update(dialect or {})
        return p.add('inspect_import_file', sampleRowLimit=10, source=dict(
            filePath=str(root / 'resources' / name), csvFormat=fmt, **other))

    for name in ['addresses.csv', 'addresses.txt', 'single.txt', 'letters.txt']:
        for row in [{}, dict(firstRowIsHeader=False), dict(firstColumnIsHeader=True)]:
            inspect(name, dict(valueSeparator=''), **row)
        inspect(name, dict(valueSeparator='', recordSeparator='\r\n'))
        inspect(name, dict(valueSeparator=';'))
    for name in ['addresses.csv', 'quotes.csv', 'blanks.csv']:
        for fmt in [dict(quote='', quoteEscape=''), dict(quoteEscape=''),
                    dict(quote="'", quoteEscape="''"), dict(recordSeparator='\r\n'),
                    dict(nullText='NA', trimWhitespace=False), dict(valueSeparator=';')]:
            inspect(name, fmt)
    for token in ['||', '|', '::', '\t', ' ', 'é']:
        inspect('pipes.txt', dict(valueSeparator=token))
    good = inspect('addresses.csv')
    p.add('inspect_import_query', resultSetId=good('resultSet', 'resultSetId'))
    preview = inspect('addresses.txt', dict(valueSeparator='', recordSeparator='\r\n'))
    p.add('inspect_import_query', resultSetId=preview('resultSet', 'resultSetId'))
    return p
