"""Java 8 migration controls for nullability, Kotlin declarations and JVM callers."""
from . import conversion
from .plan import Plan


# Run independent batches so a compilation failure in one family leaves the
# remaining readbacks useful. The Java caller is deliberately not converted.
EXPRESSIONS = {
    'Absolute': 'public int abs(int n) { return n < 0 ? -n : n; }',
    'MaybeInt': 'public int choose(boolean ok, int a, int b) { return (ok ? a : b) + 1; }',
    'JoinText': 'public String greet(String s){return "Hello " + s.trim();}',
    'MaybeText': 'public String safe(String s) {if(s==null) return ""; return s.trim();}',
    'MaybeSize': 'public int count(String s){return s == null ? 0 : s.length();}',
    'Length': 'public int count(String s){return s.length();}',
    'Forward': 'public String identity(String s){return s;}',
    'CopyText': 'public String show(String s){return "id=" + s;}',
    'SafeBranch': 'public int length(boolean use, String s){if(use) return s.length(); return 0;}',
    'RawSize': 'public int size(int[] a){return a.length;}',
    'FirstItem': 'public int first(int[] a){ return a[0]; }',
    'RunningTotal': 'public int sum(int[] nums){int n=0;for(int x:nums) n+=x;return n;}',
    'BracedTotal': 'public int sum(int[] nums){int n=0;for(int x:nums){n+=x;}return n;}',
    'WideTotal': 'public long sum(int[] nums){long n=0;for(int x:nums) n+=x;return n;}',
    'LocalInt': 'public int add(int x){int y=5;return y+x;}',
    'BothArms': 'public int choose(boolean use, int a,int b){if(use)return a;else return b;}',
}
BEANS = {
    'ReadOnly': 'private int number; public int getNumber(){return number;}',
    'OwnCount': 'private int count; public void advance(){count++;} public int getCount(){return count;}',
    'OwnText': 'private String text; public String getText(){return text;} public void clear(){text=null;}',
    'MutableNumber': 'private int value; public int getValue(){return value;} public void setValue(int n){value=n;}',
    'Clamped': 'private int value; public int getValue(){return value;} public void setValue(int n){value=Math.max(0,n);}',
    'InternalGetter': 'private int value; public int getValue(){return value;} public int other(){return getValue()+1;}',
    'InputName': 'private final String name; public InputName(String name){this.name=name;} public String getName(){return name;}',
}
UTILITIES = {
    'OnlyConstant': 'public static final int ONE = 1;',
    'OnlyFunction': 'public static int twice(int n){return n*2;}',
    'PrivateInit': 'private PrivateInit(){} public static int twice(int n){return n*2;}',
    'VisibleInit': 'public VisibleInit(){} public static int twice(int n){return n*2;}',
    'Constants': 'public static final int ONE=1; public static final int TWO=2; public static int two(){return TWO;}',
    'SharedState': 'private static int steps; public static int next(){return ++steps;}',
    'JavaCalled': 'public static int inc(int n){return n+1;}',
    'Constructed': 'public static int run(){return 5;}',
}
INHERITANCE = {
    'Parent': 'public int value(){return 3;} public int stable(){return 4;}',
    'Child': '@Override public int value(){return 8;}',
    'Root': 'public int base(){return 1;}',
    'Reader': 'public abstract int read(String name);',
}
BATCHES = (EXPRESSIONS, BEANS, UTILITIES, INHERITANCE)
HEADERS = {
    'Child': 'class Child extends Parent',
    'Reader': 'abstract class Reader',
    'OnlyConstant': 'final class OnlyConstant',
    'Constants': 'final class Constants',
}
CALLER = '''class Observer extends Root {
    int call() {
        new Constructed();
        return JavaCalled.inc(base());
    }
}'''


def extend(root):
    sources = {'Observer': CALLER}
    for group in BATCHES:
        for name, body in group.items():
            header = HEADERS.get(name, 'class ' + name)
            sources[name] = f'public {header} {{\n    {body}\n}}'
    conversion.extend(root, sources)


def cases(root):
    p = Plan()
    for batch in BATCHES:
        paths = ['src/sample/' + name for name in batch]
        p.add('convert_java_to_kotlin', file_paths=[s + '.java' for s in paths], fix_external_usages=False)
        for src in paths:
            p.add('read_file', file_path=src + '.kt')
    p.add('read_file', file_path='src/sample/Observer.java')
    return p
