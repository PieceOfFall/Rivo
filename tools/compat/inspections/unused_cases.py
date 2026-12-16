"""Java 8 declaration reachability, visibility and formal parameter diagnostics."""
from functools import partial

from . import entry_cases, null_cases

# Include repeated names in other source files. No support method calls the
# probe classes, so changing search cost must not be mistaken for a binding.
OCCURRENCES = (1, 3, 5, 8, 9, 10, 11, 12, 15, 16, 20, 32)
LIBRARY = {}
for index in range(1, max(OCCURRENCES)):
    methods = '\n'.join(f'    public int compute{n}(int x) {{ return x; }}'
                        for n in OCCURRENCES if index < n)
    LIBRARY[f'bins/Alternate{index}.java'] = f"""package bins;
public class Alternate{index} {{
{methods}
}}
"""

BODIES = {f'Name{n}': f'public int compute{n}(int x) {{ return x; }}' for n in OCCURRENCES}
MAIN = entry_cases.MAIN
for level, visibility in [('Public','public '), ('Protected','protected '), ('Default',''), ('Private','private ')]:
    for shape, prefix, result in [
        ('Static', 'static ', 'int'), ('Instance', '', 'int'), ('Void', '', 'void')
    ]:
        name = 'probe' + level + shape
        body = 'return 1;' if result == 'int' else 'System.out.print("done");'
        BODIES[level + shape] = f'{visibility}{prefix}{result} {name}(String data) {{ {body} }}'
    BODIES[level + 'Constructor'] = f'{visibility}{level}Constructor(String data) {{ System.out.print("done"); }}'

BODIES.update({
    'Annotated': '@SuppressWarnings("deprecation") public void prompt(String data) {}',
    'Suppressed': '@SuppressWarnings("unused") public void suppressed(String data) {}',
    'PrivateUsed': 'public static void main(String[] args){ serve(args); }\n    private static void serve(String[] data){}',
    'PublicUsed': 'public static void main(String[] args){ consume(args); }\n    public static void consume(String[] data){}',
    'Unrelated':'public int compute32() {return 0;} private int compute32(int i) {return i;}',
    'DefaultRepeated':'int compute32() {return 0;}',
    'ProtectedRepeated':'protected int compute32() {return 0;}',
    'StaticRepeated':'public static int compute32() {return 0;}',
    'UnusedMain':'public static void main(String[] arguments) {}',
    'EmptyMain':'public static void main(String... ignored) {}',
    'Overloaded':'public static int work(String unused){return 1;} public static int work(int id){return id;}',
    'OverridesObject':'@Override public boolean equals(Object other){ return false; }',
    'UnusedArray': MAIN + 'public void empty(String[] input) { System.out.print("hello"); }',
    'ActiveMethod': MAIN + 'public void helper(int id) { System.out.print("done"); }',
    'NoParam': MAIN + 'public void perform() { System.out.print("done"); }',
    'ConstructorUse':'public ConstructorUse(String input) {} public static void main(String[] args){new ConstructorUse(args[0]);}',
    'Scope':'public void entry(int input) { java.util.List<String> data=new java.util.ArrayList<>(); data.forEach(x -> System.out.print(input)); }',
    'Lambda':'public static void main(String[] args){ java.util.Arrays.asList(args).forEach(x -> System.out.print("x")); }',
    'SuppressReturn': '@SuppressWarnings("UnnecessaryReturn") public static void main(String[] args) { return; }',
    'SuppressReturnAlt': '@SuppressWarnings("UnnecessaryReturnStatement") public static void main(String[] args) { return; }',
    'SuppressReturnEnd': '@SuppressWarnings("ReturnAtEndOfVoidMethod") public static void main(String[] args) { return; }',
    'SuppressReturnComment': 'public static void main(String[] args) {\n        //noinspection UnnecessaryReturn\n        return;\n    }',
})

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=entry_cases.sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=entry_cases.sources)
