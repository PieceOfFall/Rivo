"""Java 8 control-flow checks. Every body compiles in isolation from the others."""
from pathlib import Path

ERRORS = {
    'NoReturn': 'int run() {}',
    'Fallthrough': 'int run(boolean ready) {\n        if (ready) return 1;\n    }',
    'VoidValue': 'void run() { return 1; }',
    'NoValue': 'String run() { return; }',
    'NoIntValue': 'int run() { return; }',
    'CtorValue': 'CtorValue() { return 1; }',
    'DeadReturn': 'int run() { return 1; return 2; }',
    'DeadThrow': 'void run() { throw new RuntimeException(); int a = 1; }',
    'DeadBranches': 'int run(boolean b) { if (b) return 1; else return 2; return 3; }',
    'DeadLoop': 'void run() { while (true) {} System.out.println(1); }',
    'DeadFor': 'void run() { for (;;) {} int a = 0; }',
    'DeadInLoop': 'void run() { while (false) { System.out.println(123); } }',
    'DeadInFor': 'void run() { for (; false;) System.out.println(123); }',
    'DeadAfterBreak': 'void run() { while (true) { break; int a = 0; } }',
    'DeadAfterContinue': 'void run(boolean b) { while (b) { continue; int a = 0; } }',
    'BreakOutside': 'void run() { break; }',
    'ContinueOutside': 'void run() { continue; }',
    'MissingLabel': 'void run() { break absent; }',
    'LabelTarget': 'void run() { block: { continue block; } }',
    'NotSet': 'int run() { int count; return count; }',
    'SelfRead': 'int run() { int delta = delta + 1; return delta; }',
    'HalfSet': 'int run(boolean ready) { int value; if (ready) value = 3; return value; }',
    'Compound': 'int run() { int total; total += 1; return total; }',
    'Increment': 'int run() { int x; ++x; return x; }',
    'Unicode': 'int run() { String s = "😀"; int 次数; return 次数; }',
    'WhileSet': 'int run(boolean b) { int x; while (b) { x = 1; break; } return x; }',
    'FinalLocal': 'int run() { final int n = 2; n = 4; return n; }',
    'FinalTwice': 'int run() { final int n; n = 2; n = 4; return n; }',
    'FinalMaybe': 'int run(boolean b) { final int n; if (b) n = 2; n = 3; return n; }',
    'FinalParam': 'int run(final int size) { size++; return size; }',
    'FinalInLoop': 'void run(boolean b) { final int n; while (b) { n = 1; } }',
    'Duplicate': 'int run() { int a = 0; int a = 1; return a; }',
    'DuplicateParam': 'void run(int x, int x) {}',
    'ShadowParam': 'void run(int x) { if (x > 0) { int x = 1; } }',
    'BadIf': 'void run() { if (1) System.out.println(1); }',
    'BadWhile': 'void run() { while ("yes") {} }',
    'LambdaCapture': 'void run() { int n = 1; Runnable r = () -> System.out.println(n); n++; }',
    'LambdaParam': 'void run(int n) { Runnable r = () -> { int n = 3; }; }',
    'DeadTry': 'int run() { try { return 1; } finally {} return 2; }',
    'TryPath': 'int run(boolean b) { try { if (b) return 1; } finally {} }',
    'SwitchPath': 'int run(int x) { switch (x) { case 1: return x; } }',
    'DeadSwitch': 'int run(int x) { switch (x) { case 1: return 1; default: return 0; } return 2; }',
}
CLEAN = {
    'BothSet': 'int run(boolean b) { final int n; if (b) n = 1; else n = 2; return n; }',
    'BranchReturns': 'int run(boolean b) { int n; if (b) return 1; else n = 2; return n; }',
    'IfTrue': 'int run() { if (true) return 1; return 2; }',
    'WhileBreak': 'int run(boolean b) { while (true) { if (b) break; return 1; } return 2; }',
    'Forever': 'String run() { for (;;) { if (System.nanoTime() == 0) return null; } }',
    'DoOnce': 'int run() { int n; do { n = 4; } while (false); return n; }',
    'FinalBreak': 'int run() { final int n; while (true) { n = 3; break; } return n; }',
    'Independent': 'void run(boolean b) { if (b) { int a = 0; } else { int a = 1; } }',
    'Label': 'void run(boolean b) { out: for (;;) { if (b) break out; } }',
    'FinallyReturns': 'int run(boolean b) { try { if (b) return 1; } finally { return 2; } }',
    'AllSwitch': 'int run(int x) { switch (x) { case 1: case 2: return 2; default: return 0; } }',
    'Captured': 'Runnable run(int n) { return () -> System.out.println(n); }',
    'Anon': 'Runnable run() { return new Runnable() { public void run() { return; } }; }',
    'EarlyValue': 'int run(boolean b) { int x; if (b) x = 1; else throw new Error(); return x; }',
}


def sources(examples=None):
    errors, clean = (ERRORS, CLEAN) if examples is None else (examples.ERRORS, examples.CLEAN)
    imports = getattr(examples, 'IMPORTS', '')
    for name, body in {**errors, **clean}.items():
        path = Path('src/checks') / (name + '.java')
        prefix = '' if body.startswith(('{', 'static {')) else 'public '
        yield path, f'package checks;\n\n{imports}public class {name} {{\n    {prefix}{body}\n}}\n'


def extend(root, examples=None):
    for path, text in sources(examples):
        file = root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        with file.open('x', encoding='utf-8') as out:
            out.write(text)


def cases(root, examples=None):
    files = []
    for path, text in sources(examples):
        assert (root / path).read_text(encoding='utf-8') == text, f'Changed {path}'
        files.append(str(path))
        yield 'get_file_problems', {'filePath': str(path), 'errorsOnly': True}
    for start in range(0, len(files), 10):
        yield 'lint_files', {'files': files[start:start + 10], 'min_severity': 'error'}
