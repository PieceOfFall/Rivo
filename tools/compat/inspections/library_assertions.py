"""Java 8 assertion contracts from compiled Spring, JUnit and AssertJ libraries."""
from functools import partial
import hashlib
import os
from pathlib import Path
import shutil
from xml.sax.saxutils import quoteattr

from . import null_cases, parameter_cases

FIXTURE = Path(__file__).resolve().parents[3] / 'tests/fixtures/inspections/libraries'
SOURCES = {p.relative_to(FIXTURE).as_posix(): p.read_text(encoding='utf-8')
           for p in sorted(FIXTURE.rglob('*.java'))}
BODIES = dict(parameter_cases.BODIES)
TERMINALS = ['isNotNull()', 'check()', 'get()', 'exists()', 'self()', 'touch()']
for prefix, start, calls in [
    ('Generic', 'flow.NativeFlow.of(s)', TERMINALS),
    ('Plain', 'flow.Other.start(s)', ['isNotNull()', 'check()', 'verify(s)', 'get()', 'size()', 'exists()']),
    ('Native', 'new flow.NativeFlow<String>()', TERMINALS),
    ('Fluent', 'assertThat(s)', ['isEmpty()', 'isEqualTo("x")', 'as("x")', 'isNotBlank()',
                                'hasSize(1)', 'isNull()', 'isNotNull()']),
]:
    for expr in calls:
        BODIES[prefix + expr.split('(')[0]] = f'{start}.{expr};return s==null?0:s.length();'

OPTIONS = dict(bodies=BODIES, library=SOURCES, generate=parameter_cases.sources)


def verify_archives(root):
    """Keep this recorded baseline reproducible without checking in any dependency."""
    expected = {}
    for line in (FIXTURE / 'reference.sha256').read_text(encoding='ascii').splitlines():
        digest, name = line.split()
        expected[name] = digest
    actual = {}
    for jar in (root / 'libs').glob('*.jar'):
        with jar.open('rb') as source:
            digest = hashlib.sha256()
            for block in iter(partial(source.read, 1 << 20), b''):
                digest.update(block)
        actual[jar.name] = digest.hexdigest()
    if expected != actual:
        raise ValueError(f'Expected the Java 8 libraries listed in {FIXTURE / "reference.sha256"}')


def extend(root, classpath, *, reference=True):
    folder = root / 'libs'
    folder.mkdir()
    for raw in classpath.split(os.pathsep):
        jar = Path(raw).resolve(strict=True)
        if not jar.is_file() or jar.suffix != '.jar' or (folder / jar.name).exists():
            raise ValueError(f'Expected a distinct local JAR: {jar}')
        shutil.copyfile(jar, folder / jar.name)
    if reference:
        verify_archives(root)
    urls = (f'jar://$MODULE_DIR$/libs/{p.name}!/' for p in sorted(folder.glob('*.jar')))
    nodes = ''.join(f'<root url={quoteattr(url)} />' for url in urls)
    xml = (f'<orderEntry type="module-library"><library><CLASSES>{nodes}</CLASSES>'
           '<JAVADOC/><SOURCES/></library></orderEntry>')
    iml = root / 'sample.iml'
    iml.write_text(iml.read_text().replace('</component>', xml + '</component>'))
    null_cases.extend(root, **OPTIONS)


def cases(root):
    verify_archives(root)
    yield from null_cases.cases(root, **OPTIONS)
