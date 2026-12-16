"""Java 8 debugger suggestions across method, branch and lambda boundaries."""
from functools import partial
from pathlib import Path

from . import logpoint_cases, null_cases

LIBRARY = logpoint_cases.LIBRARY
MAIN = 'public static void main(String[] args)'
CALL = 'System.out.println(args.length);'
BODIES = {}
for name, header in {
    'Main': MAIN, 'Static': 'public static void show(String[] args)',
    'Instance': 'public void show(String[] args)', 'LikeMain': 'public void main(String[] args)',
}.items():
    for pattern, body in {
        'Only': CALL, 'Before': 'args[0]="x";' + CALL,
        'After': CALL + 'return;', 'Guard': 'if(args.length>0)' + CALL,
        'GuardBlock': 'if(args.length>0){' + CALL + '}',
        'Nested': 'if(args.length>0){args[0]="x";' + CALL + '}',
        'Lambda': 'java.util.Arrays.asList(args).forEach(a -> System.out.println(a));',
        'OneLine': CALL,
    }.items():
        BODIES[name + pattern] = (header, body)

for label in ['Blank', 'Print', 'Format', 'Append', 'Err', 'FullyQualified', 'Parenthesized',
              'OtherClass', 'LocalAlias', 'Suppressed', 'LeadingComment', 'TrailingComment',
              'Guard', 'Each', 'Loop', 'Body', 'Block', 'Multiline', 'ReceiverSplit',
              'IfThenElse', 'ValueLiteral', 'ValueNewCall', 'ValueNewChain', 'ValueObject',
              'ValueArrayInit', 'ValueMutation', 'ValueJoin', 'ValueCondition']:
    BODIES['With' + label] = (MAIN, 'args[0]="q";\n' + logpoint_cases.BODIES[label] + ';')

for label, stmt in {
    'Return':'if(args.length>0) return;\n' + CALL,
    'Then':'if(args.length>0) ' + CALL + '\nelse return;',
    'Else':'if(args.length==0)return;else ' + CALL,
    'FinalBlock':'if(args.length>0){' + CALL + '}else{' + CALL + '}',
    'Declaration':'String s=args[0];\nSystem.out.println(s);',
    'AfterBlock':'if(args.length>1) { ' + CALL + ' } args[0]="a";',
    'Comment':'// test\n' + CALL,
    'ExtraSemi':CALL+';',
    'TwoCalls':CALL+'System.err.println(args.length);',
    'ThreeCalls':CALL+CALL+CALL,
    'TwiceInBlock':'if(args.length>0){'+CALL+CALL+'}',
    'OnePerLine':'if(args.length>0)\n    '+CALL+'\nelse\n    '+CALL,
    'Catch':'try { args[0]="x"; } catch(Exception e) { System.out.println(e); }',
}.items():
    BODIES['Case' + label] = (MAIN, stmt)


def sources(bodies):
    for name, (header, body) in bodies.items():
        if name.endswith("OneLine"):
            method = f'{header} {{ {body} }}'
        else:
            method = f'{header} {{\n        {body}\n    }}'
        yield Path('src/discarded') / (name + '.java'), f"""package discarded;
public class {name} {{
    {method}
}}
"""


extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=sources)
