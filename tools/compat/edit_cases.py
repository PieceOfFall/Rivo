"""Write-side MCP behavior in the disposable Java 8 sample."""
from sample import MAIN, API, USE

TEXT = 'scratch/original.txt'
DATA = 'start\n    tagged\nbody\nend'
DRAFT = 'src/review/Draft.java'
CODE = """package review;
import java.time.Clock;
import java.util.ArrayList;
import java.util.List;
public class Draft{public List<String> words(String s){List<String>l=new ArrayList<>();l.add(s);return l;}}
"""
GREETING = 'src/sample/Greeting.java'


def verify(root, *, fresh=False):
    for name, body in ((GREETING, MAIN), ('src/sample/Formatter.java', API),
                       ('src/sample/Caller.java', USE)):
        path = root / name
        if path.resolve() != path or path.read_text(encoding='utf-8') != body:
            raise ValueError('Expected the disposable sample.py project')
    if fresh:
        for name in ('scratch', 'src/review'):
            directory = root / name
            if directory.is_symlink() or directory.exists():
                raise ValueError('Use a new sample for every capture')


def read(path):
    return 'read_file', dict(file_path=path)


def patch(body):
    return 'apply_patch', dict(input=f'*** Begin Patch\n{body}\n*** End Patch')


def files():
    create = 'create_new_file'
    yield create, dict(pathInProject=TEXT, text='old')
    yield create, dict(pathInProject=TEXT, text='forbidden')
    yield create, dict(pathInProject=TEXT, text='no', overwrite=False)
    yield read(TEXT)
    yield create, dict(pathInProject=TEXT, text=DATA, overwrite=True)
    yield create, dict(pathInProject='scratch/empty')
    for path in ['scratch', 'scratch/', '', TEXT + '/child']:
        yield create, dict(pathInProject=path, text='a')
    yield read(TEXT)
    yield read('scratch/empty')
    for args in ({}, dict(input=''), dict(patch='bad'), dict(input='*** Begin Patch\n*** Delete File: a')):
        yield 'apply_patch', args
    for invalid in ('', '*** Unknown Thing', '*** Add File: scratch/bad\ninvalid',
                    f'*** Update File: {TEXT}', f'*** Update File: {TEXT}\n@@',
                    f'*** Update File: {TEXT}\n@@\ninvalid'):
        yield patch(invalid)
    for change in ('@@\nstart\n@@\nopening', '@@\n-tagged\n+  new',
                   '@@ opening\n-body\n+result', '@@\n-end\n+closing\n*** End of File',
                   '@@\n-absent\n+other', '@@\n+tail'):
        yield patch(f'*** Update File: {TEXT}\n{change}')
        yield read(TEXT)
    yield 'apply_patch', dict(patch=f'--- a/{TEXT}\n+++ b/{TEXT}\n@@ -1 +1 @@\n-opening\n+start')
    yield read(TEXT)
    yield patch(f'*** Update File: {TEXT}\n@@\n-start\n+other\n@@\n-absent\n+missing\n'
                '*** Add File: scratch/new.txt\n+accepted\n*** Delete File: scratch/absent\n'
                '*** Add File: scratch/new.txt\n+duplicate')
    yield read(TEXT)
    yield read('scratch/new.txt')
    yield patch('*** Delete File: scratch/new.txt\n*** Add File: scratch/new.txt\n+again\n'
                '*** Update File: scratch/new.txt\n*** Move to: scratch/done.txt\n@@\n-again\n'
                '+done\n*** Update File: scratch/done.txt\n@@\n+tail')
    yield read('scratch/done.txt')
    yield read('scratch/new.txt')
    yield patch(f'*** Update File: scratch/done.txt\n*** Move to: {TEXT}\n@@\n-tail\n+stop')
    yield read('scratch/done.txt')
    yield read(TEXT)
    yield patch('*** Delete File: scratch/done.txt')
    yield read('scratch/done.txt')

def formatting():
    yield 'create_new_file', dict(pathInProject=DRAFT, text=CODE)
    for name in ('optimize_imports', 'reformat_file'):
        for files in ([], [DRAFT], [DRAFT], [DRAFT, TEXT], ['src/review/No.java'],
                      [TEXT], ['src/review'], ['.']):
            yield name, dict(files=files)
            if DRAFT in files:
                yield read(DRAFT)
    yield 'create_new_file', dict(pathInProject=DRAFT, text=CODE, overwrite=True)
    yield 'reformat_file', dict(files=[DRAFT], optimizeImports=True)
    yield read(DRAFT)


def renames():
    def rename(symbol, new, **kwargs):
        return ('rename_refactoring', dict(pathInProject=GREETING, symbolName=symbol,
                                           newName=new, preview=True, **kwargs))
    yield rename('Greeting', 'Salute')
    yield rename('normalize', 'upper')
    yield rename('format', 'upper')
    yield rename('format', 'upper', line=10, column=19)
    for index in (0, 1, 2, 3):
        yield rename('format', 'label', targetIndex=index)
    yield rename('format', 'text', contextSnippet='format(int number)')
    yield rename('format', 'text', contextSnippet='no method')
    yield rename('missing', 'upper')
    yield rename('PREFIX', 'HEAD')
    yield rename('normalize', 'a b')
    yield rename('normalize', 'normalize')
    yield rename('value', 'newValue')
    yield rename('format', 'other', line=2)
    yield rename('format', 'other', column=1)
    yield read(GREETING)
    for symbol, new in (('words', 'entries'), ('s', 'name'), ('Draft', 'Report')):
        for preview in (True, False):
            yield 'rename_refactoring', dict(pathInProject=DRAFT, symbolName=symbol, newName=new,
                                              preview=preview)
    yield read('src/review/Report.java')
    yield read(DRAFT)


def cases(root):
    verify(root)
    yield from files()
    yield from formatting()
    yield from renames()
