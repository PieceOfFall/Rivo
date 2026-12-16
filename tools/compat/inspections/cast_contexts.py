"""Java 8 conversion contexts including static access, assignment and null."""
from functools import partial

from . import null_cases

LIBRARY = {
    "nulls/CastTarget.java": """package nulls;
final class CastTarget {
    static int ignored = 2;
    public static int stat() { return 2; }
    public int read() { return 3; }
    public int get() { return 4; }
    public void call() {}
}
""",
}
BODIES = {
    "CastStaticString": "return ((String)args[0]).valueOf(1).length();",
    "StaticStringName": "String s=args[0];return ((String)s).valueOf(1).length();",
    "StaticStringNull": "String s=null;return ((String)s).valueOf(1).length();",
    "StaticConstant": "return ((Integer)Integer.valueOf(1)).MAX_VALUE;",
    "StaticSource": "CastTarget a=new CastTarget();return ((CastTarget)a).stat();",
    "StaticField": "CastTarget a=new CastTarget();return ((CastTarget)a).ignored;",
    "InstanceSource": "CastTarget a=new CastTarget();return ((CastTarget)a).read();",
    "InstanceSourceVoid": "CastTarget a=new CastTarget();((CastTarget)a).call();return 5;",
    "InstanceThis": "CastTarget a=null;return ((CastTarget)a).get();",
    "SameText": "return ((String)args[0]).toString().length();",
    "SameStringClass": "return ((String)args[0]).getClass().hashCode();",
    "StringReceiver": "return ((CharSequence)args[0]).toString().length();",
    "StringChar": "return ((CharSequence)args[0]).charAt(0);",
    "StringSub": "return ((CharSequence)args[0]).subSequence(0,1).length();",
    "ObjectWait": "((Object)args[0]).notifyAll();return 0;",
    "NullSame": "String s=args[0]; return s==(String)null ? 1 : 2;",
    "NullOther": "String s=args[0]; return s==(Object)null ? 1 : 2;",
    "NullTest": "return (String)null instanceof String ? 1 : 2;",
    "AssignNull": "String s; s=(String)null;return s==null ? 1 : 2;",
    "ReturnBox": "Integer n=args.length; return (int)n;",
    "BoxRef": "Object x=(Integer)args.length;return x.hashCode();",
    "BoxObject": "Object x=(Object)args.length;return x.hashCode();",
    "WidenObject": "Object x=(long)args.length;return x.hashCode();",
    "CastZero": "int n=(int)'a';return n;",
    "PromoteLong": "long l=(long)args.length;return (int)l;",
    "FloatAssign": "double d=(double)args.length; return (int)d;",
    "ActualRounding": "double d=(float)2147483647;return (int)d;",
    "CastArrayExpr": "return ((String[])new String[2]).length;",
    "IdentityCall": "return ((String)String.valueOf(42)).length();",
    "SameUnary": "return (int)(-args.length);",
    "SameStringSum": 'return ((String)("ab"+args.length)).length();',
    "NestedCast": "return (int)(int)args.length;",
    "DoubleWrapped": "return (int)(((args.length+1)*2));",
    "SameFallback": "return (int)(args.length==1 ? 42 : 3);",
    "ByteArg": "byte b=1;return (int)b;",
    "ShortArray": "byte[] b={1};return (int)b[0];",
    "SuppressMethod": "@SuppressWarnings(\"RedundantCast\") int i=(int)args.length;return i;",
}
extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY)
