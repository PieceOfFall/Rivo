"""Java 8 casts across assignment, overload, promotion, null and receiver contexts."""
from functools import partial

from . import null_cases

LIBRARY = {
    "nulls/Choose.java": """package nulls;
final class Choose {
    static int pick(Object value) { return 1; }
    static int pick(String value) { return 2; }
    static int pick(int value) { return 3; }
    static int pick(long value) { return 4; }
    static int one(Object value) { return 5; }
    static int varargs(Object... values) { return 6; }
}
""",
}
BODIES = {
    "SameInt": "return (int) args.length;",
    "SameConstant": "return (int) 42;",
    "SameIntExpr": "return (int) (args.length + 1);",
    "SameNegative": "return (int)-2;",
    "SameLocal": "int n=args.length; return (int)n;",
    "SameArray": "return ((String[])args).length;",
    "SameArrayRead": "return ((String)args[0]).length();",
    "SameString": 'return ((String)"one").length();',
    "SameFqn": "return ((java.lang.String)args[0]).length();",
    "SameParam": "return ((String)(args[0])).length();",
    "MethodResult": "return ((String)args[0].trim()).length();",
    "Boxed": "Integer n=args.length; return (Integer)n;",
    "Unbox": "Integer n=args.length; return (int)n;",
    "BoxNumber": "Number n=(Integer)args.length; return n.intValue();",
    "Narrow": "return (byte)args.length;",
    "NarrowConst": "byte n=(byte)3; return n;",
    "NumericShift": "return (int)(((long) args.length) << 24);",
    "Floating": "return ((double)args.length)/3==1 ? 1 : 0;",
    "Promoted": "return args.length + (int)'a';",
    "PromoteFirst": "long x=(long)args.length + 1; return (int)x;",
    "LongLiteral": "long x=(long)12; return (int)x;",
    "Comparison": "return args.length == (int)0 ? 0 : 1;",
    "BooleanCast": "return (boolean)(args.length>1) ? 4 : 3;",
    "ArrayToObject": "Object x=(Object)args; return x.hashCode();",
    "ObjectToString": "Object x=args[0]; return ((String)x).length();",
    "AssignUp": "CharSequence text=(CharSequence)args[0];return text.length();",
    "AssignArray": "Object[] data=(Object[]) args; return data.length;",
    "NullCompare": "return ((String)null)==null ? 0 : 1;",
    "NullReturn": "String s=(String)null;return s==null ? 1 : 0;",
    "Lock": "synchronized ((Object)args) { return 7; }",
    "ObjectEquals": "return ((Object)args[0]).equals(args[1]) ? 1 : 0;",
    "ObjectText": "return ((Object)args[0]).toString().length();",
    "ObjectHash": "return ((Object)args[0]).hashCode();",
    "ObjectClass": "return ((Object)args[0]).getClass().hashCode();",
    "InterfaceCall": "return ((CharSequence)args[0]).length();",
    "PickObject": "return Choose.pick((Object)args[0]);",
    "PickString": "return Choose.pick((String)args[0]);",
    "PickInt": "return Choose.pick((int)args.length);",
    "PickLong": "return Choose.pick((long)args.length);",
    "PickNull": "return Choose.pick((Object)null);",
    "SelectNull": "return Choose.pick((String)null);",
    "SingleTarget": "return Choose.one((Object)args[0]);",
    "VarargElement": "return Choose.varargs((Object)args);",
    "Lambda": "java.util.function.Supplier<String> s=(java.util.function.Supplier<String>) () -> args[0];return s.get().length();",
    "Comment": "return (int) /* keep */ args.length;",
    "Suppressed": "//noinspection RedundantCast\nreturn (int)args.length;",
}

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY)
