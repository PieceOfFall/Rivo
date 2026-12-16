"""Java 8 discarded return values and value-producing calls with side effects."""
from functools import partial

from . import null_cases


def discarded(prefix, receiver, methods):
    return {prefix + key: f'{receiver}.{expr}; return args.length;' for key, expr in methods.items()}


BODIES = {
    **discarded('String', 'args[0]', {
        'Trim': 'trim()', 'Substring': 'substring(1)', 'Char': 'charAt(0)',
        'Length': 'length()', 'Empty': 'isEmpty()', 'Hash': 'hashCode()',
        'Equals': 'equals(args[1])', 'Replace': 'replace("a","b")',
        'ReplaceAll': 'replaceAll("a","b")', 'Text': 'toString()',
        'Matches': 'matches("x")', 'Starts': 'startsWith(args[1])',
        'Split': 'split(",")', 'Index': 'indexOf("x")', 'Intern': 'intern()',
        'Compare': 'compareTo(args[1])', 'Bytes': 'getBytes()',
        'Upper': 'toUpperCase(java.util.Locale.ROOT)', 'Chars': 'chars()',
    }),
    **discarded('Object', '((Object)args[0])', {
        'Hash': 'hashCode()', 'Text': 'toString()', 'Equals': 'equals(args[1])',
        'Class': 'getClass()',
    }),
    **discarded('Objects', 'java.util.Objects', {
        'Equality': 'equals(args[0],args[1])', 'Check': 'requireNonNull(args[0])',
        'Text': 'toString(args[0])', 'Hash': 'hashCode(args[0])', 'Null': 'isNull(args[0])',
    }),
    **discarded('Numbers', 'Integer', {
        'Parse': 'parseInt(args[0])', 'Of': 'valueOf(args[0])',
        'Sign': 'signum(args.length)', 'Text': 'toString(args.length)',
    }),
    **discarded('Math', 'Math', {
        'Abs': 'abs(args.length)', 'Min': 'min(args.length, 2)',
        'Random': 'random()', 'Plus': 'addExact(args.length, 42)',
    }),
    **discarded('System', 'System', {
        'Nanos': 'nanoTime()', 'Time': 'currentTimeMillis()',
        'Property': 'getProperty(args[0])', 'Env': 'getenv(args[0])',
    }),
    **discarded('Lists', 'java.util.Arrays.asList(args)', {
        'Size': 'size()', 'Empty': 'isEmpty()', 'Contains': 'contains("x")',
        'Get': 'get(0)', 'Set': 'set(0,"x")', 'Add': 'add("x")',
        'Remove': 'remove("x")', 'Array': 'toArray()', 'Iterator': 'iterator()',
        'Sort': 'sort(null)', 'Stream': 'stream()', 'Index': 'indexOf("x")',
    }),
    **discarded('Maps', 'new java.util.HashMap<String,String>()', {
        'Get': 'get(args[0])', 'Keys': 'keySet()', 'Contains': 'containsKey(args[0])',
        'Put': 'put(args[0],args[1])', 'Remove': 'remove(args[0])',
    }),
    **discarded('Builder', 'new StringBuilder(args[0])', {
        'Append': 'append("x")', 'Text': 'toString()', 'Length': 'length()',
        'Delete': 'delete(0,1)', 'Reverse': 'reverse()', 'Substring': 'substring(1)',
    }),
    **discarded('Option', 'java.util.Optional.ofNullable(args[0])', {
        'Get': 'get()', 'Present': 'isPresent()', 'Or': 'orElse("")',
        'Map': 'map(String::trim)', 'Use': 'ifPresent(System.out::print)',
    }),
    **discarded('Stream', 'java.util.Arrays.stream(args)', {
        'Count': 'count()', 'Map': 'map(String::trim)', 'Find': 'findAny()',
        'Visit': 'forEach(System.out::print)', 'Array': 'toArray()',
    }),
    'LocalValue': 'String s=args[0]; s.trim(); return s.length();',
    'LocalConsumed': 'String s=args[0]; return s.trim().length();',
    'LocalReassigned': 'String s=args[0]; s=s.trim(); return s.length();',
    'Nested': 'String s=args[0]; s.trim().substring(0); return s.length();',
    'LambdaVoid': 'java.util.function.Consumer<String> c=s -> s.trim(); c.accept(args[0]);return 0;',
    'LambdaBlock': 'java.util.function.Consumer<String> c=s -> {s.trim();}; c.accept(args[0]);return 0;',
    'TryParse': 'try{Integer.parseInt(args[0]);return 1;}catch(NumberFormatException ex){return 0;}',
    'TrySub': 'try{args[0].substring(2);return 1;}catch(IndexOutOfBoundsException ex){return 0;}',
    'FileDelete': 'new java.io.File(args[0]).delete();return 0;',
    'FileExists': 'new java.io.File(args[0]).exists();return 0;',
    'FileDirectories': 'new java.io.File(args[0]).mkdirs();return 0;',
    'UserLength': 'class Text{int length(){return args.length;}} new Text().length();return 0;',
    'UserMutation': 'class Text{int n; int length(){return n++;}} new Text().length();return args.length;',
    'UserStatic': 'class Math{int abs(int n){return n;}} new Math().abs(args.length);return 0;',
    'Suppressed': '//noinspection IgnoreResultOfCall' + '\n' + 'args[0].trim();return args.length;',
}

extend = partial(null_cases.extend, bodies=BODIES)
cases = partial(null_cases.cases, bodies=BODIES)
