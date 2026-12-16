"""Compare database discovery and local import/export without a database login."""
from .plan import Plan

CSV = 'resources/sample.csv'
EXPORT = dict(addColumnHeader=True, addRowHeader=False, addTableDdl=False, addQuery=False,
              isTransposed=False, excludedColumnIndices=[], addComputedColumns=False,
              addGeneratedColumns=False)


def extend(root):
    resources = root / 'resources'
    (resources / 'rows.csv').write_text(
        'id,name,name,,amount\n1,Ada,B,,1.20\n2,小明,C,ok,2.40\n', encoding='utf-8')
    (resources / 'latin.txt').write_bytes(b"id;city\r\n1;Montr\xe9al\r\n2;Z\xfcrich\r\n")
    (resources / 'empty.csv').touch()
    (resources / 'marks.tsv').write_text('name\tmark\nAda\t10\nTest\t11\n', encoding='utf-8')


def cases(root):
    p = Plan()
    # The absent connection and loopback port do not point at a live database.
    missing = 'rivo-absent'
    connection = dict(connectionId=missing)
    schema = dict(**connection, databaseName='sample', schemaName='public')
    target = dict(**schema, tableName='students')
    p.add('list_database_connections')
    p.add('list_data_extractors')
    p.add('list_database_schemas', **connection)
    p.add('list_schema_object_kinds', **connection)
    p.add('list_schema_objects', **schema)
    p.add('test_database_connection', id=missing)
    p.add('introspect_schema', **schema)
    p.add('get_database_object_description', **schema, objectName='students', kind='table')
    p.add('list_recent_sql_queries', **connection)
    p.add('preview_table_data', **target)
    p.add('execute_sql_query', **schema, queryText='SELECT 1')
    p.add('cancel_sql_query', sessionId=2147483647)
    p.add('fetch_query_result', resultSetId=missing, offset=0)
    p.add('inspect_import_query', resultSetId=missing)
    p.add('import_data', resultSetId=missing, target=target, columnMappings=[])

    def file(path=CSV, count=10, **overrides):
        source = dict(filePath=str(root / path), **overrides)
        return p.add('inspect_import_file', sampleRowLimit=count, source=source)

    one = file(count=1)
    file('resources/rows.csv')
    file('resources/marks.tsv')
    file('resources/empty.csv')
    file('missing.csv')
    file(count=0)
    file(count=-1)
    file(count=10001)
    file(charset='UTF-8')
    file(charset='no-such-charset')
    file(firstRowIsHeader=False)
    file(firstColumnIsHeader=True)
    dialect = dict(valueSeparator=';', recordSeparator='\r\n', quote='"',
                   quoteEscape='""', nullText='NULL', trimWhitespace=True)
    latin = file('resources/latin.txt', charset='ISO-8859-1', csvFormat=dialect)
    file('resources/latin.txt', charset='ISO-8859-1',
         csvFormat=dict(dialect, valueSeparator=''))
    token = one('resultSet', 'resultSetId')
    for count in [1, 2, 0, -1, 10001]:
        p.add('inspect_import_query', resultSetId=token, sampleRowLimit=count)
    p.add('inspect_import_query', resultSetId=latin('resultSet', 'resultSetId'), sampleRowLimit=2)
    p.add('fetch_query_result', resultSetId=token, offset=0, pageSize=1)
    p.add('export_query_result', resultSetId=token, extractorName='CSV',
          fileName='fileprobe', preview=True, exportConfig=EXPORT)
    p.add('export_query_result', resultSetId=missing, extractorName='CSV',
          fileName='probe', preview=True, exportConfig=EXPORT)
    p.add('fetch_query_result', resultSetId=missing, offset=-1)
    p.add('inspect_import_file', source=dict(filePath=CSV))
    file('resources/message.txt', firstRowIsHeader=False)
    file(count=100)
    # Configuration belongs only to the disposable sample. Never request a connection test.
    params = dict(dbms='PostgreSQL', url='jdbc:postgresql://127.0.0.1:1/rivo', needToCheckDs=False)
    p.add('edit_database_connection', **connection, **params)
    p.add('create_database_connection', name='Rivo test', **params)
    p.add('list_database_connections')
    p.add('execute_cross_db_query', queryText='SELECT 1')
    return p
