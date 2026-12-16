"""Read portable text fixtures without connecting to a database."""
from .plan import Plan

FILES = {
    'records.csv': 'id,name\n' + ''.join(f'{i},item{i}\n' for i in range(1, 1205)),
    'headers.csv': 'id,name\n',
    'quotes.csv': 'id,title\n1,"Hello, ""team"""\n2,"multi\nline"\n',
    'crlf.csv': 'id,name\r\n1,Ada\r\n2,Lin\r\n',
    'bom.csv': '\ufeffid,name\n1,Ada\n2,Lin\n',
    'unicode.csv': '编号,地名\n1,上海\n2,Montréal\n',
    'semicolon.txt': 'id;name\n1;Ada\n2;Lin\n',
    'pipe.txt': 'id|name\n1|Ada\n2|Lin\n',
    'table.tsv': 'id\titem\n1\tred\n2\tblue\n',
    'typed.csv': 'id,big,rate,active,created\n1,4000000000,1.00,true,2022-04-12\n2,12,0.25,false,2023-03-10\n',
    'plain.csv': '1,2\n3,4\n5,6\n',
    'words.csv': 'one,two\nred,blue\ngreen,black\n',
    'objects.json': '[{"item":1,"name":"Ada"},{"item":2,"name":"Lin"}]\n',
    'lines.jsonl': '{"item":1,"name":"Ada"}\n{"item":2,"name":"Lin"}\n',
}


def extend(root):
    for name, text in FILES.items():
        (root / 'resources' / name).write_bytes(text.encode('utf-8'))


def cases(root):
    p = Plan()

    def inspect(name, limit=5, **options):
        source = dict(filePath=str(root / 'resources' / name), **options)
        return p.add('inspect_import_file', source=source, sampleRowLimit=limit)

    records = inspect('records.csv', 1)
    for count in [0, 2, 99, 1001, 5000]:
        p.add('inspect_import_query', resultSetId=records('resultSet', 'resultSetId'),
              sampleRowLimit=count)
    for name in list(FILES)[1:]:
        inspect(name)
    for name in ['words.csv', 'plain.csv', 'headers.csv']:
        for header in [True, False]:
            inspect(name, firstRowIsHeader=header)
    for separator in ['\n', '\r\n']:
        dialect = dict(valueSeparator=',', recordSeparator=separator, quote='"',
                       quoteEscape='""', nullText='', trimWhitespace=False)
        inspected = inspect('crlf.csv', csvFormat=dialect)
        p.add('inspect_import_query', resultSetId=inspected('resultSet', 'resultSetId'))
    for charset in ['UTF-8', 'utf8', 'US-ASCII', 'Windows-1252']:
        inspect('unicode.csv', charset=charset)
    for args in [dict(offset=-1), dict(offset=0, pageSize=-1), dict(offset=0, pageSize=0)]:
        p.add('fetch_query_result', resultSetId='unknown-result', **args)
    for count in [1001, 5000]:
        large = inspect('records.csv', count)
    for size in [1, 500, 1000, 1001, 10000]:
        p.add('fetch_query_result', resultSetId='unknown-result', offset=0, pageSize=size)
    p.add('inspect_import_query', resultSetId=large('resultSet', 'resultSetId'),
          sampleRowLimit=5000)
    return p
