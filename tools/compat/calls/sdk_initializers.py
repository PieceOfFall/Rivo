"""Compare source initializers with the same declarations in a compiled SDK."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path('src/sample/Factory.java')
SOURCE = Path(__file__).resolve().parents[3] / 'tests/fixtures/navigation/initializers/Factory.java'


def extend(root):
    (root / FILE).write_bytes(SOURCE.read_bytes())


def cases(root):
    assert (root / FILE).read_bytes() == SOURCE.read_bytes()
    for method, paths in [
        ('sample.Factory.take(int)', ['sample.Example.COUNT', 'sample.Example.nested',
                                      'sample.Example.lazy', 'sample.Example.item',
                                      'sample.Example', 'sample.Example()', 'sample.OnlyBlock']),
        ('sample.Factory.take(String)', ['sample.Example.wrong']),
        ('java.lang.Integer.parseInt(String)', ['java.util.prefs.FileSystemPreferences.SYNC_INTERVAL',
                                                'com.sun.org.apache.xml.internal.security.signature.Manifest.referenceCount']),
        ('java.lang.Boolean.getBoolean(String)', []),
        ('java.lang.Integer.getInteger(String,int)', []),
        ('java.lang.Long.getLong(String,long)', []),
        ('java.lang.Integer.getInteger(String)', []),
        ('java.lang.Long.getLong(String)', []),
        ('java.time.ZoneOffset.ofHours(int)', []),
        ('java.time.ZoneId.of(String)', []),
        ('java.time.Duration.ofSeconds(long)', []),
        ('java.nio.charset.Charset.forName(String)', []),
        ('java.util.regex.Pattern.compile(String,int)', []),
        ('java.util.Collections.emptyIterator()', []),
        ('java.util.Collections.emptyEnumeration()', []),
    ]:
        for path in [None, *paths]:
            name, params = ask(method, 1, 'INCOMING_CALLS')
            params.update(maxChildren=500, maxNodes=501)
            if path:
                params.update(treePath=[path])
            yield name, params
