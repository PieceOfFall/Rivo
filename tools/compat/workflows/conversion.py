"""Convert small Java 8 files and read back the Kotlin sources."""
from pathlib import Path
import shutil
from zipfile import ZipFile

from .plan import Plan

STDLIB = Path('lib/kotlin-stdlib.jar')

SOURCES = {
    'Value': 'public final class Value { public int triple(int n) { return n * 3; } }',
    'Label': '''public class Label {
    private final String text;
    public Label(String text) { this.text = text; }
    public String getText() { return text; }
}''',
    'Choice': '''public class Choice {
    public int abs(int n) { return n < 0 ? -n : n; }
}''',
    'Names': '''public class Names {
    public String greet(String name) { return "Hi " + name.trim(); }
}''',
    'Flags': '''public final class Flags {
    public static final int READY = 2;
    public static boolean ready(int v) { return v == READY; }
}''',
    'Named': 'public interface Named { String name(); }',
    'Totals': '''public final class Totals {
    public int sum(int[] nums) {
        int n = 0;
        for (int x : nums) n += x;
        return n;
    }
}''',
    'Counter': '''public class Counter {
    private int count;
    public void add() { count++; }
    public int getCount() { return count; }
}''',
}


def attach_runtime(root, source):
    """A Kotlin facet alone leaves IDEA's converter disabled."""
    with ZipFile(source) as runtime:
        if 'kotlin/Unit.class' not in runtime.namelist():
            raise ValueError('Expected the JVM Kotlin standard library')
    dest = root / STDLIB
    dest.parent.mkdir(exist_ok=True)
    shutil.copyfile(source, dest)
    iml = root / 'sample.iml'
    library = '''  <orderEntry type="module-library">
   <library name="KotlinJavaRuntime">
    <CLASSES><root url="jar://$MODULE_DIR$/lib/kotlin-stdlib.jar!/" /></CLASSES>
    <JAVADOC />
    <SOURCES />
   </library>
  </orderEntry>
'''
    iml.write_text(iml.read_text(encoding='utf-8').replace(' </component>',
                   library + ' </component>', 1), encoding='utf-8')


def extend(root, sources=SOURCES):
    iml = root / 'sample.iml'
    facet = '<component name="FacetManager"><facet type="kotlin-language" name="Kotlin"/></component>'
    iml.write_text(iml.read_text().replace('</module>', facet + '</module>'))
    for name, code in sources.items():
        (root / f'src/sample/{name}.java').write_text('package sample;\n\n' + code + '\n',
                                                      encoding='utf-8')


def cases(root):
    p = Plan()
    for path in [[], ['notes.txt'], ['src/sample/Missing.java']]:
        p.add('convert_java_to_kotlin', file_paths=path)
    for name in SOURCES:
        src = 'src/sample/' + name
        p.add('convert_java_to_kotlin', file_paths=[src + '.java'], fix_external_usages=False)
        p.add('read_file', file_path=src + '.kt')
    return p
