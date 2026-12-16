"""Read-only MCP calls for sample.py. No command execution, edits or network requests."""
JAVA = 'src/sample/Greeting.java'
CALLER = 'src/sample/Caller.java'
INTERFACE = 'src/sample/Formatter.java'
TEXT = 'resources/message.txt'


def cases(root):
    for name in ['get_project_modules', 'get_project_dependencies', 'get_repositories',
                 'get_run_configurations', 'git_status', 'get_changelists',
                 'xdebug_get_debugger_status', 'jvm_debug_list_exception_breakpoints',
                 'jvm_debug_list_method_breakpoints']:
        yield name, {}
    yield 'get_run_configurations', {'filePath': JAVA}
    yield 'git_status', {'includeUntracked': False}
    yield 'get_changelists', {'includeFiles': True, 'maxFilesPerChangelist': 2}
    for path, depth in [('src', 1), ('src', 2), ('resources', 3), ('missing', 1)]:
        yield 'list_directory_tree', {'directoryPath': path, 'maxDepth': depth}
    for name in ['Greeting.java', '*.java', 'src/**/*.java', 'message', 'foo.bin']:
        yield 'search_file', {'q': name}
    yield 'search_file', {'q': '*.java', 'paths': ['src/sample'], 'limit': 2}
    for term in ['format(', 'Hello, ', 'Ada', '🌏', 'NORESULT']:
        yield 'search_text', {'q': term}
    yield 'search_text', {'q': 'format', 'paths': ['src/sample/Greeting.java'], 'limit': 2}
    for pattern in [r'format\(', r'\bformat\b', 'Hello, [A-Z][a-z]+', '你好 .', '[']:
        yield 'search_regex', {'q': pattern}
    for query in ['Greeting', 'Greeting.normalize', 'sample.Greeting.format', 'normalize',
                  'sample.Formatter.format', 'main', 'PREFIX', 'unknownSymbol']:
        yield 'search_symbol', {'q': query}
    for name, line, col in [(JAVA, 5, 16), (JAVA, 10, 20), (JAVA, 11, 18),
                            (JAVA, 11, 28), (JAVA, 24, 34), (JAVA, 25, 34),
                            (CALLER, 5, 29), (INTERFACE, 9, 13), (JAVA, 2, 1)]:
        yield 'get_symbol_info', {'filePath': name, 'line': line, 'column': col}
    for name in ['sample.Greeting.main', 'sample.Greeting.normalize',
                 'sample.Formatter.format', 'sample.Greeting.format',
                 'sample.Greeting.format(int)']:
        for kind in ['INCOMING_CALLS', 'OUTGOING_CALLS']:
            yield 'analyze_calls', {'symbolFqn': name, 'analysisKind': kind, 'depth': 2}
    yield 'read_file', {'file_path': TEXT}
    for offset, limit in [(1, 3), (2, 2), (2, 3), (5, 1), (-2, 2), (8, 10), (0, 2)]:
        yield 'read_file', {'file_path': TEXT, 'offset': offset, 'limit': limit}
    yield 'read_file', {'file_path': 'not-here.txt'}
    yield 'get_file_problems', {'filePath': JAVA, 'errorsOnly': True}
    yield 'lint_files', {'files': [JAVA, CALLER], 'min_severity': 'error'}
    yield 'inspect_import_file', {'source': {'filePath': str(root / 'resources/sample.csv')}}
    yield 'execute_tool', {'command': 'search_symbol --q sample.Greeting'}
    yield 'execute_tool', {'command': 'read_file --file_path resources/message.txt --limit 2'}


def edge_cases(root):
    """Independent edge set. Keep the baseline small and stable for replays."""
    for name in ('search_file', 'search_text', 'search_regex', 'search_symbol'):
        for args in ({'q': ' '}, {'q': 'format', 'limit': -1}):
            yield name, args
    for q in ('[', '(', '*', 'a{', r'\x', '(?i)hello', '(?<=Hello, )Ada',
              '(?:Ada|Lin)(?=\\n)', '(?=Hello)', 'Hello(?!, Lin)', r'(l)\1',
              r'\QHello,\E', '^', '$', r'\z', r'\Z', '(?m)^$', '^.*$',
              r'\R', r'\h', r'\b', r'\w+(?=,)', r'\w+', r'\d+', r'(?U)\w+'):
        yield 'search_regex', {'q': q, 'paths': [TEXT]}
    for path in ['src', 'sample', 'src/sample', 'src/sample/', 'src/', 'src/**',
                 'src/*', 'src/sample/*', 'src/samp*', '!src/sample', '!src',
                 './src/sample', 'Caller.java', CALLER, '../outside',
                 str(root / 'src/sample'), str(root / CALLER)]:
        yield 'search_file', {'q': '*.java', 'paths': [path]}
    for file, offset, limit in [(TEXT, 1, 0), (TEXT, 1, -1), (TEXT, 1, 5001),
                                (TEXT, 7, 1), ('resources', 1, 1), ('absent.txt', 0, 1)]:
        yield 'read_file', {'file_path': file, 'offset': offset, 'limit': limit}
    for path, depth in [(TEXT, 1), ('src', -1), ('src', 0)]:
        yield 'list_directory_tree', {'directoryPath': path, 'maxDepth': depth}
    for file in [CALLER, INTERFACE, TEXT, 'missing.java', str(root / JAVA)]:
        yield 'get_run_configurations', {'filePath': file}
    for f in (JAVA, CALLER, INTERFACE, TEXT, 'missing.java'):
        yield 'get_file_problems', {'filePath': f, 'errorsOnly': False}
        yield 'lint_files', {'files': [f]}
    for files in [[], [JAVA, 'missing.java'], ['src/sample']]:
        yield 'lint_files', {'files': files}
    yield 'lint_files', {'files': [CALLER], 'min_severity': 'wrong'}
    for line, col in [(0, 1), (28, 1), (28, 2), (500, 1), (1, 0), (1, 300),
                      (5, 1000), (1, 10), (6, 38), (11, 22), (11, 36), (10, 33),
                      (22, 25), (14, 21), (14, 31), (18, 25), (23, 19), (24, 29)]:
        yield 'get_symbol_info', {'filePath': JAVA, 'line': line, 'column': col}
    for file in [TEXT, 'missing.java']:
        yield 'get_symbol_info', {'filePath': file, 'line': 1, 'column': 1}
    for name in ['sample.Greeting', 'sample.Formatter', 'sample.Greeting.Greeting()',
                 'sample.Greeting.PREFIX', 'sample.Greeting.format(String)',
                 'sample.Greeting.format(java.lang.String)', 'sample.Greeting.main(java.lang.String[])',
                 'missing.Class.noSuchMethod']:
        for direction in ['INCOMING_CALLS', 'OUTGOING_CALLS']:
            yield 'analyze_calls', {'symbolFqn': name, 'analysisKind': direction, 'depth': 1}
    for name, depth in [('main', 0), ('main', 1), ('main', 3), ('normalize', 2)]:
        yield 'analyze_calls', {'symbolFqn': 'sample.Greeting.' + name,
                                'analysisKind': 'OUTGOING_CALLS', 'depth': depth, 'maxChildren': 2}
    for key, flag in [('firstRowIsHeader', False), ('firstColumnIsHeader', True)]:
        yield 'inspect_import_file', {'source': {'filePath': str(root / 'resources/sample.csv'),
                                                 key: flag}}
    for command in ['read_file --file_path missing.java', 'get_project_modules',
                    'get_run_configurations']:
        yield 'execute_tool', {'command': command}
