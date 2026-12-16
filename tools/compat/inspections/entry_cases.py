"""Java 8 launch signatures, unused declarations and terminal returns."""
from functools import partial
from pathlib import Path

from . import null_cases

BODIES = {}
for name, header in {
    'Ordinary': 'public static void main(String[] args)',
    'Varargs': 'public static void main(String... args)',
    'Qualified': 'public static void main(java.lang.String[] args)',
    'CStyle': 'public static void main(String args[])',
    'Instance': 'public void main(String[] args)',
    'NoArgs': 'public static void main()',
    'NoStatic': 'public void main()',
    'Private': 'private static void main(String[] args)',
    'Protected': 'protected static void main(String[] args)',
    'Default': 'static void main(String[] args)',
    'IntArg': 'public static void main(int arg)',
    'TwoArgs': 'public static void main(String[] args,int code)',
    'Scalar': 'public static void main(String arg)',
    'Objects': 'public static void main(Object[] args)',
    'Capital': 'public static void Main(String[] args)',
    'InstanceScalar': 'public void main(String arg)',
    'Helper': 'public static void print(String[] args)',
    'HelperInt': 'public static void print(int arg)',
    'HelperPrivate': 'private void print(String[] args)',
    'HelperEmpty': 'public void print()',
    'HelperStatic': 'public static void print()',
}.items():
    BODIES['Entry' + name] = header + ' { System.out.print("test"); }'

MAIN = 'public static void main(String[] args) { System.out.print(args.length); }\n    '
for name, stmt in {
    'ReturnType':'public static int main(String[] args) { return args.length; }',
    'InstanceInt':'public int main(String[] args) { return args.length; }',
    'Hidden':'@SuppressWarnings("ConfusingMainMethod") public void main(String[] args) {}',
    'Overload':MAIN + 'public static void main(String args) { System.out.print(args); }',
    'OverloadNone':MAIN + 'public static void main() { System.out.print("x"); }',
    'OverloadInt':MAIN + 'public static void main(int x) { System.out.print(x); }',
    'Used':'public static void main(String[] args) { main(1); }\n    static void main(int x){ System.out.print(x); }',
    'UnusedVoid':'public void sample(int x) { System.out.print(x); }',
    'UnusedInt':'public int sample(String[] items) { return items.length; }',
    'UnusedStrings':'public String sample(String x) { return x.trim(); }',
    'UnusedRun':'public int run(String x) { return x.length(); }',
    'Active':MAIN + 'public void show(String[] a) { System.out.print(a); }',
    'ActiveInstance':MAIN + 'public int count(int x) { return x; }',
    'ActivePrivate':MAIN + 'private static void show(String[] a) { System.out.print(a); }',
    'Members':'public int size; public int get() { return size; } private int price; private void run(){}',
    'FieldOnly':'public int count; private boolean done;',
}.items():
    BODIES['Type' + name] = stmt

for name, body in {
    'Only': 'return;', 'After':'System.out.print(args); return;',
    'Comment':'System.out.print(args); return; // stop\n',
    'Before':'if (args.length>0)return; System.out.print(args);',
    'If':'if(args.length>0)return;', 'IfBlock':'if(args.length>0){return;}',
    'Else':'if(args.length>0){System.out.print(args);}else{return;}',
    'ElseThen':'if(args.length>0)return;else System.out.print(args);',
    'Both':'if(args.length>0)return;else return;',
    'Loop':'for(String v:args) { System.out.print(v); return; }',
    'Nested':'{ System.out.print(args); return; }',
    'Try':'try {System.out.print(args);return;} finally {System.out.print("end");}',
    'Catch':'try {System.out.print(args);}catch(RuntimeException e){return;}',
    'Finally':'try {System.out.print(args);} finally {return;}',
    'Synchronized':'synchronized(args){System.out.print(args);return;}',
    'Label':'stop: {System.out.print(args);return;}',
    'Switch':'switch(args.length){case 1:return;default:return;}',
    'Lambda':'Runnable task = () -> { System.out.print(args); return; }; task.run();',
    'LambdaOnly':'Runnable task = () -> { return; }; task.run();',
    'LambdaEarly':'Runnable task = () -> { if(args.length>0)return; System.out.print(args); }; task.run();',
    'Suppressed':'//noinspection UnnecessaryReturn\nreturn;',
}.items():
    BODIES['Return' + name] = 'public static void main(String[] args) {\n        ' + body + '\n    }'
BODIES['ReturnConstructor'] = 'public ReturnConstructor(){System.out.print("test");return;}'


def sources(bodies):
    for name, body in bodies.items():
        yield Path('src/discarded') / (name + '.java'), f"""package discarded;
public class {name} {{
    {body}
}}
"""


extend = partial(null_cases.extend, bodies=BODIES, generate=sources)
cases = partial(null_cases.cases, bodies=BODIES, generate=sources)
