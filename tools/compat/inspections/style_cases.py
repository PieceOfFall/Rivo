"""Java 8 declarations, locks, conditionals and inspection suppressions."""
from functools import partial
from pathlib import Path

from . import null_cases

BODIES = {
    'MonitorParam': 'synchronized(args) {return args.length;}',
    'MonitorParen': 'synchronized((args)) {return args.length;}',
    'MonitorLocal': 'Object lock = new Object(); synchronized (lock) {return args.length;}',
    'MonitorLocalFinal': 'final Object lock=args; synchronized(lock) { return args.length; }',
    'MonitorAlias': 'Object first=args; Object next=first; synchronized(next) {return 1;}',
    'MonitorRebound': 'Object lock=args; lock=args[0]; synchronized(lock) {return args.length;}',
    'MonitorFor': 'for (String s:args) synchronized(s){return 1;} return 0;',
    'MonitorCatch': 'try {return args.length;}catch(RuntimeException e){ synchronized(e) {return 0;} }',
    'MonitorLambda': 'java.util.function.Function<Object,Integer> f=v->{ synchronized(v){return 1;} }; return f.apply(args);',
    'MonitorField': 'synchronized(LOCK){return args.length;}',
    'MonitorQualified': 'synchronized(MonitorQualified.LOCK){return args.length;}',
    'MonitorMember': 'synchronized(args[0]){return args.length;}',
    'MonitorLiteral': 'synchronized("text"){return args.length;}',
    'MonitorClass': 'synchronized(Object.class){return args.length;}',
    'MonitorNew': 'synchronized(new Object()){return args.length;}',
    'MonitorPrivate': 'final Object lock=LOCK; synchronized(lock){return args.length;}',
    'MonitorSuppressed': '//noinspection SynchronizationOnLocalVariableOrMethodParameter\nsynchronized(args){return args.length;}',
    'MonitorAnnotation': 'synchronized(args){return args.length;}',
    'MonitorWrongSuppression': '//noinspection unused\nsynchronized(args){return args.length;}',
    'MonitorSibling': 'synchronized(args){return args.length;}',
    'PostfixParam': 'return args.length;',
    'PostfixBoth': 'return args.length;',
    'PostfixReturn': 'return sample().length;',
    'PostfixField': 'return cache.length;',
    'PostfixLocal': 'int values[] = {args.length}; return values[0];',
    'PostfixMany': 'int first[]={1}, second[]={2}; return first[0]+second[0];',
    'PostfixMixed': 'int[] first={1}, second[]={{2}}; return first[0]+second[0][0];',
    'PostfixFor': 'for (String a[]=args; a.length > 0;) return a[0].length();return 0;',
    'PostfixEnhanced': 'for (String row[]:new String[][]{args}) return row.length; return 0;',
    'PostfixSuppress': '//noinspection CStyleArrayDeclaration\nint data[]={2};return data[0];',
    'PrefixLocal': 'String[] data=args; return data.length;',
    'PrefixMulti': 'int[][] first = {{1}};return first[0][0];',
    'UnicodeLocal': 'int 数量=args.length; return 数量;',
    'UnicodeParam': 'return 数组.length;',
    'UnicodeStrings': 'return "你好，世界".length()+args.length;',
    'UnicodeComment': '// 有效的注释\nreturn args.length;',
    'UnicodeLabel': '标记: if(args.length == 0) break 标记;return args.length;',
    'UnicodeMethod': 'return 计算(args.length);',
    'UnicodeField': 'return 数字+args.length;',
    'UnicodeMixed': 'int total额=args.length;return total额;',
    'UnicodeAccent': 'int café=args.length; return café;',
    'UnicodeHidden': '//noinspection NonAsciiCharacters\nint 总数=args.length;return 总数;',
    'UnicodeEscapes': r'int \u03c0=args.length; return \u03c0;',
    'SwitchSimple': 'switch(args.length){case 1:return 1; default:return 0;}',
    'SwitchTwo': 'switch(args.length){case 1:return 1;case 2:return 9; default:return 0;}',
    'SwitchGrouped': 'switch(args.length){case 1:case 2:return 1; default:return 0;}',
    'SwitchDefault': 'switch(args.length){default:return 0;}',
    'SwitchEmpty': 'switch(args.length){} return args.length;',
    'SwitchBreak': 'switch(args.length){case 1:break;}return args.length;',
    'SwitchFall': 'int x=0;switch(args.length){case 1:x++; default:x++;}return x;',
    'SwitchNoDefault': 'switch(args.length){case 1:return 1;}return 0;',
    'SwitchAll': 'switch(args.length){case 1:return 1;case 2:return 2;case 3:return 5;default:return 6;}',
    'SwitchString': 'switch(args[0]){case "yes":return 1;default:return 2;}',
    'SwitchNested': 'switch(args.length){case 1:switch(args[0]){case "w":return 12;}break;}return 0;',
    'SwitchSuppressed': '//noinspection SwitchStatementWithTooFewBranches\nswitch(args.length){case 1:return 1; default:return 0;}',
    'Repeated': 'if(args.length==1)return 1; if(args.length==1)return 2;return 0;',
    'RepeatedElse': 'if(args.length==1)return 1;else if(args.length==1)return 2;return 0;',
    'RepeatedLog': 'if(args.length==1)args[0]=""; if(args.length==1)return 2;return 0;',
    'RepeatedFlip': 'if(args.length==1)return 1; if(1==args.length)return 2;return 0;',
    'RepeatedNested': 'if(args.length==1){if(args.length==1)return 2;}return 0;',
    'RepeatedReset': 'String s=args[0];if(s==null)return 1; s=args[1];if(s==null)return 2;return 0;',
    'RepeatedGap': 'if(args.length==1)return 1; if(args.length==2)return 3; if(args.length==1)return 2;return 0;',
    'RepeatedEffect': 'if(next())return 1; if(next())return 2;return 0;',
}

LOCK = 'private static final Object LOCK=new Object();'
MEMBERS = {
    'MonitorField': LOCK, 'MonitorQualified': LOCK, 'MonitorPrivate': LOCK,
    'MonitorSibling': 'private static final Object args = new Object();',
    'PostfixReturn': 'static int sample()[]{return new int[]{1};}',
    'PostfixField': 'static String cache[] = {"item"};',
    'UnicodeMethod': 'static int 计算(int n){return n + 1;}',
    'UnicodeField': 'static int 数字=42;',
    'RepeatedEffect': 'static boolean next(){return System.nanoTime()>0;}',
}


def sources(bodies):
    for name, body in bodies.items():
        params = {'PostfixParam': 'String args[]', 'PostfixBoth': 'String[] args[]',
                  'UnicodeParam': 'String[] 数组'}.get(name, 'String[] args')
        invoke = 'new String[][]{args}' if name == 'PostfixBoth' else 'args'
        prefix = ('@SuppressWarnings("SynchronizationOnLocalVariableOrMethodParameter")\n    '
                  if name == 'MonitorAnnotation' else '')
        lines = body.replace('\n', '\n        ')
        yield Path('src/nulls') / f'{name}.java', f"""package nulls;
public class {name} {{
    {MEMBERS.get(name, '')}
    public static void main(String[] args) {{
        System.exit(run({invoke}));
    }}
    {prefix}static int run({params}) {{
        {lines}
    }}
}}
"""


extend = partial(null_cases.extend, bodies=BODIES, generate=sources)
cases = partial(null_cases.cases, bodies=BODIES, generate=sources)
