"""Executable Java 8 fixtures and strict-mode requests for isolated testing."""

from sample import MAIN, API, USE

GREETING = 'src/sample/Greeting.java'
ECHO = 'src/sample/Echo.java'
SEVERAL = 'src/sample/Several.java'
VALUE = 'src/sample/Value.java'
RESOURCE = 'resources/message.txt'
SOURCES = {
    ECHO: """package sample;

public class Echo {
    public static void main(String[] args) throws Exception {
        int length = Integer.parseInt(args[0]);
        if (length < 0) {
            System.out.println(Echo.class.getResource("/message.txt") != null);
            System.out.println(System.getProperty("java.specification.version"));
            System.out.println(">" + String.join("|", args));
            System.out.println(System.getenv("SAMPLE_HELLO"));
            return;
        }
        StringBuilder value = new StringBuilder();
        for (int i = 0; i < length; i++) value.append(i % 10);
        if (args.length > 1) {
            for (int i = 0; i < Integer.parseInt(args[1]); i++) System.out.println(value);
        } else System.out.print(value.toString());
    }
}
""",
    SEVERAL: """package sample;

class First {
    public static void main(String[] args) { System.out.println("first"); }
    private int x;
}

class Second {
    int y;
    public static void main(String[] args) { System.out.println("second"); }
}
""",
    VALUE: """package sample;
public class Value {
    public int get() { return 7; }
}
""",
}


def extend(root):
    for name, body in SOURCES.items():
        (root / name).write_text(body, encoding='utf-8')


def verify(root):
    """Never overwrite a source in a developer project with a broken fixture."""
    files = {**SOURCES, GREETING: MAIN, 'src/sample/Formatter.java': API,
             'src/sample/Caller.java': USE}
    for name, body in files.items():
        src = root / name
        if (src.resolve() != src or not src.is_file() or src.stat().st_nlink != 1
                or src.read_text(encoding='utf-8') != body):
            raise ValueError('Use a fresh sample.py --execution project')
    if set((root / 'src').rglob('*.java')) != {root / name for name in files}:
        raise ValueError('Unexpected Java sources in execution project')


def launches():
    info = 'get_run_configurations'
    run = 'execute_run_configuration'
    yield info, {}
    for path in (GREETING, SEVERAL, ECHO, RESOURCE, 'src/sample/Caller.java',
                 'src/sample/Missed.java', 'src', ''):
        yield info, dict(filePath=path)
    yield 'build_project', dict(rebuild=True, timeout=120_000)
    for files in ([], [GREETING], ['src/sample/Missing.java'], ['src/sample'], ['notes.txt'],
                  [RESOURCE], ['resources/'], ['.idea/misc.xml'], [RESOURCE, GREETING],
                  ['bad.txt', 'src/sample/Missing.java']):
        yield 'build_project', dict(filesToRebuild=files, timeout=60_000)
    yield run, dict(configurationName='Greeting')
    for line in (1, 5, 6, 11, 22, 27, 28, 0, -1, 99):
        yield run, dict(filePath=GREETING, line=line)
    for path in ('src/sample/Caller.java', 'src/sample/Formatter.java',
                 'src/sample/Missed.java', RESOURCE):
        yield run, dict(filePath=path, line=2)
    for params in ({}, dict(configurationName='Missing'), dict(configurationName=''),
                   dict(line=2), dict(filePath=GREETING), dict(configurationName='Greeting', line=2),
                   dict(configurationName='Greeting', filePath=GREETING, line=22)):
        yield run, params
    for line in (1, 3, 4, 5, 7, 8, 9, 10, 11, 12):
        yield run, dict(filePath=SEVERAL, line=line)
    for args in ('-1 "test me" abc', "-1 'hello world' ", '-1 "" "tail without quote'):
        yield run, dict(filePath=ECHO, line=4, programArguments=args, envs={'SAMPLE_HELLO': 'world'})
    for args in ('0', '9999', '10000', '10001', 'oops', '12 0', '100 800'):
        yield run, dict(filePath=ECHO, line=7, programArguments=args)
    yield run, dict(filePath=ECHO, line=7, programArguments='1', workingDirectory='resources')
    yield run, dict(configurationName='Greeting', waitForExit=False)
    yield run, dict(configurationName='Greeting', timeout=1)


def terminals():
    run = 'execute_terminal_command'
    for args in ('"hello world" next', "'hello world' next", r'hello\ world next',
                 '"" two', '"unmatched value', 'one  two\tthree', r'"x\"y" one',
                 '--foo="1 2" end', r'a\b c\d', '🌏 中文', '{one,two}', '$HOME | &'):
        yield run, dict(command='printf [%s] ' + args, executeInShell=False)
    for cmd in ('pwd', ' ', 'rivo-no-this-command'):
        yield run, dict(command=cmd)
    for n in (-1, 0, 1, 2):
        yield run, dict(command='printf none', maxLinesCount=n, truncateMode='NONE')
    for n in (3, 4, 5, 6, 7):
        for mode in ('MIDDLE', 'START', 'END', 'NONE'):
            yield run, dict(command=r"printf '1\n2\n3\n4\n5\n6\n7\n8\n9\n10'",
                            executeInShell=True, maxLinesCount=n, truncateMode=mode)
    for cmd in (r"printf 'hello\r\nAda\rby\r\n'", "printf 'hi'; printf 'err' >&2; exit 3",
                "printf %065536d 0", "printf %065537d 0", "printf %065534d🌏x 0"):
        yield run, dict(command=cmd, executeInShell=True, truncateMode='NONE')
    yield run, dict(command='sleep 1', timeout=100)


def errors():
    """Each program has a single failing source. Restore it as the final case."""
    for stmt in ('return "wrong";', 'return java.util.List.of(1).get(0);',
                 'return new Unknown();', 'return noSuchVariable;', 'return 8',
                 'return Math.abs("oops");', 'return "test".indexOf();',
                 'String value = "🌏"; return "boo";', 'return 7;'):
        yield 'create_new_file', dict(pathInProject=VALUE, overwrite=True,
                                      text=SOURCES[VALUE].replace('return 7;', stmt))
        yield 'build_project', dict(filesToRebuild=[VALUE], timeout=60_000)
        if stmt == 'return "wrong";':
            for files in ([GREETING], [RESOURCE], ['src/sample'], []):
                yield 'build_project', dict(filesToRebuild=files, timeout=60_000)
        if stmt == 'return noSuchVariable;':
            yield 'execute_run_configuration', dict(filePath=GREETING, line=22, timeout=30_000)
    yield 'build_project', dict(timeout=60_000)


def cases(root):
    verify(root)
    yield from launches()
    yield from terminals()
    yield from errors()
