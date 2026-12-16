"""Check Java 8 declaration, identifier and monitor rules around local scopes."""
from functools import partial

from . import null_cases

BODIES = {
    'LockNewFinal': 'final Object k=new Object(); synchronized(k){return 1;}',
    'LockAliasFinal': 'final Object k=Holder.K; synchronized(k){return 1;}',
    'LockAlias': 'Object k=Holder.K; synchronized(k){return 1;}',
    'LockMutableField': 'final Object k=Holder.key; synchronized(k){return 1;}',
    'LockReassignedField': 'Object k=Holder.K; k=args; synchronized(k){return 1;}',
    'LockFactory': 'final Object k=Holder.key(); synchronized(k){return 1;}',
    'LockElement': 'final Object k=args[0]; synchronized(k){return 1;}',
    'LockLocalAlias': 'final Object k=new Object(); final Object m=k; synchronized(m){return 1;}',
    'LockLocalInner': 'class C { int f(){ synchronized(args){return 1;} } } return new C().f();',
    'LockCaptured': 'java.util.function.Supplier<Integer> f=()->{synchronized(args){return 1;}};return f.get();',
    'LockCatchMulti': 'try{return args.length;}catch(NullPointerException|ArithmeticException e){synchronized(e){return 1;}}',
    'LockCast': 'synchronized ((Object)args) {return 1;}',
    'LockVarargs': 'class C {int f(Object... x){synchronized(x){return 1;}}}return new C().f((Object)args);',
    'LockPattern': 'Object k=Holder.key; if(k!=null)synchronized(k){return 1;}return 0;',
    'LockSuppressLocal': '@SuppressWarnings("SynchronizationOnLocalVariableOrMethodParameter") Object k=args; synchronized(k){return 1;}',
    'LabelBreak': '标签: while(args.length>0){break 标签;}return 1;',
    'LabelContinue': '标签: for(int i=0;i<args.length;i++){continue 标签;}return 1;',
    'IdNum': 'int 数1=args.length;return 数1;',
    'IdUnder': 'int _总数=args.length;return _总数;',
    'IdDollar': 'int $总数=args.length;return $总数;',
    'IdCamel': 'int 额Total=args.length;return 额Total;',
    'IdParts': 'int total_数量=args.length;return total_数量;',
    'IdTwo': 'int a宽b高=args.length;return a宽b高;',
    'IdLetters': 'int 汉Ω=args.length;return 汉Ω;',
    'IdSuppressed': '@SuppressWarnings("NonAsciiCharacters") int 汉A=0;return 汉A;',
    'IdClass': 'class 人 { int id(){return args.length;} } 人 bio=new 人();return bio.id();',
    'IdParameterized': 'class 表<T> { T id(T t){return t;} } 表<String> b=new 表<>();return b.id(args[0]).length();',
    'DimsLambda': 'java.util.function.Function<String[],Integer> f=(String items[])->items.length;return f.apply(args);',
    'DimsComment': 'String names /* elements */ []=args;return names.length;',
    'DimsLocalType': 'class C {int items[][]={{1}}; int f(String s)[]{return items[s.length()];}} return new C().f(args[0])[0];',
    'DimsAnon': 'return new Object(){int rows()[]{return new int[]{args.length};}}.rows()[0];',
    'DimsSuppressed': '@SuppressWarnings("CStyleArrayDeclaration") int rows[]={1};return rows[0];',
    'DimsMany': 'int[] first[]={new int[0]},second[][]=new int[0][][];return first.length+second.length;',
    'SwitchPairFall': 'switch(args.length){case 1:case 2:return 0; default:return 1;}',
    'SwitchDefaultFirst': 'switch(args.length){default:return 1;case 1:return 0;}',
    'SwitchFall': 'switch(args.length){case 1:default:return 1;}',
    'SwitchEmptyBody': 'switch(args.length){case 1:}return 1;',
    'SwitchDefaultBreak': 'switch(args.length){default:break;}return 1;',
    'SwitchNested': 'switch(args.length){case 1:switch(args[0]){case "a":return 1; default:return 2;}default:return 3;}',
    'SwitchEmptyComment': 'switch(args.length){ /* no action */ }return 1;',
    'SwitchSuppressed': '//noinspection SwitchStatementWithTooFewBranches\nswitch(args.length){case 1:return 2; default:return 1;}',
}

LOCK = """package nulls;
public class Holder {
    public static final Object K = new Object();
    public static Object key = new Object();
    public static Object key() {return K;}
}
"""

LIBRARY = {'nulls/Holder.java': LOCK}
extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY)
