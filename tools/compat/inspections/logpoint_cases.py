"""Java 8 console logpoints in different statement and expression contexts."""
from functools import partial

from . import discarded_chains, null_cases

LIBRARY = {
    "bins/Effects.java": """package bins;
public final class Effects {
    public static int value;
    public static int update() { return ++value; }
    public static String read(String s) { return s.trim(); }
    public static final java.io.PrintStream out = System.out;
}
"""
}

BODIES = {
    'Blank': 'System.out.println()', 'Print': 'System.out.print(args[0])',
    'Format': 'System.out.printf("%s",args[0])', 'Append': 'System.out.append(args[0])',
    'Err': 'System.err.println(args[0])', 'FullyQualified': 'java.lang.System.out.println(args[0])',
    'Parenthesized': '(System.out).println(args.length)', 'OtherClass': 'bins.Effects.out.println(args.length)',
    'LocalAlias': 'java.io.PrintStream out=System.out;out.println(args.length)',
    'Suppressed': '//noinspection JavaPrintToLogpoint\nSystem.out.println(args[0])',
    'LeadingComment': '/* marker */ System.out.println(args[0])',
    'TrailingComment': 'System.out.println(args[0]); // marker',
    'Consecutive': 'System.out.println(args[0]);System.out.println(args[1])',
    'Separate': 'System.out.println(args[0]);\nSystem.out.println(args[1])',
    'Guard': 'if(args.length>0) System.out.println(args[0])',
    'GuardNext': 'if(args.length>0)\n    System.out.println(args[0])',
    'GuardBlock': 'if(args.length>0){System.out.println(args[0]);}',
    'Each': 'for(String s:args) System.out.println(s)',
    'EachBlock': 'for(String s:args){System.out.println(s);}',
    'Loop': 'for(int i=0;i<args.length;i++) System.out.println(args[i])',
    'Body': 'java.util.Arrays.asList(args).forEach(x -> System.out.println(x))',
    'Block': 'java.util.Arrays.asList(args).forEach(x -> {System.out.println(x);})',
    'Reference': 'java.util.Arrays.asList(args).forEach(System.out::println)',
    'Assignment': 'int j=0;System.out.println(j=1)',
    'Increment': 'int i=args.length;System.out.println(i++)',
    'Changed': 'System.out.println(++bins.Effects.value)',
    'Multiline': 'System.out.println(\n        args[0]\n)',
    'ReceiverSplit': 'System.out\n    .println(args[0])',
    'AfterDeclaration': 'String a=args[0];System.out.println(a)',
    'BeforeStatement': 'System.out.println(args.length);args[0]="x"',
    'Again': 'System.out.println(args.length);System.out.println(args.length)',
    'IfThenElse': 'if(args.length>1) System.out.println(args[0]); else System.out.println(args.length)',
}
for label, argument in {
    'Literal':'"log"', 'Empty':'""', 'Number':'4', 'Boolean':'true', 'Character':"'a'",
    'Field':'bins.Effects.value', 'Array':'args', 'Index':'args[0]', 'Length':'args.length',
    'Object':'new Object()', 'String':'new String(args[0])', 'ArrayInit':'new int[args.length]',
    'NewCall':'new java.util.ArrayList<String>().size()', 'NewChain':'new StringBuilder().append(args[0]).toString()',
    'Read':'bins.Effects.read(args[0])', 'Mutation':'bins.Effects.update()',
    'Property':'System.getProperty("java.home")', 'Clock':'System.nanoTime()',
    'Nested':'args[0].toUpperCase().length()', 'Cast':'(Object)args[0]', 'Parentheses':'(args[0])',
    'Join':'"a="+args[0]', 'NestedNew':'"a="+new Object()',
    'FormatString':'String.format("%s",args[0])', 'Condition':'args.length>0?args[0]:"x"',
    'Operation':'args.length+1', 'Equality':'args.length==2', 'Class':'String.class',
}.items():
    BODIES['Value' + label] = f'System.out.println({argument})'

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
