"""Java 8 container mutation, queries, aliases and control flow."""
from functools import partial

from . import discarded_chains, empty_containers, null_cases

LIBRARY = empty_containers.LIBRARY
BODIES = {}
for family, declaration, methods in [
    ('Items', 'java.util.List<String> a=new java.util.ArrayList<>()', {
        'NoUse': '', 'Add': 'a.add("a")', 'AddAll': 'a.addAll(java.util.Arrays.asList(args))',
        'ReadThenAdd':'a.size();a.add("x")', 'AddThenRead':'a.add("x");a.size()',
        'Sort':'a.sort(null)', 'RemoveIf':'a.removeIf(String::isEmpty)',
        'Indexed':'a.remove(0)', 'Get':'a.get(0)', 'Set':'a.set(0,"a")',
        'Retain':'a.retainAll(java.util.Arrays.asList(args))', 'Replace':'a.replaceAll(String::trim)',
        'ToArray':'a.toArray()', 'String':'a.toString()', 'Iterator':'a.iterator()',
        'Stream':'a.stream()', 'Parallel':'a.parallelStream()', 'Iterate':'for(String s:a) System.out.println(s)',
        'Fetch':'System.out.println(a.get(0))', 'IsEmpty':'System.out.println(a.isEmpty())',
        'RemoveUsed':'System.out.println(a.remove("a"))', 'AddUsed':'System.out.println(a.add("x"))',
        'ReadThenClear':'System.out.println(a.size());a.clear()', 'ClearThenRead':'a.clear();a.size()',
        'EscapeAfter':'a.clear();bins.Store.fill(a)', 'Escaped':'bins.Store.fill(a);a.remove("x")',
        'EscapedReset':'bins.Store.fill(a);a.clear();a.remove("x")',
        'Nested':'a.remove(a.add("x"))', 'StaticFill':'java.util.Collections.addAll(a,args);a.clear()',
        'StaticSort':'java.util.Collections.sort(a);a.clear()', 'Passed':'System.out.println(a)',
        'PassAndRead':'System.out.println(a);a.clear()', 'AliasRead':'java.util.List<String> b=a;b.clear()',
        'AliasMutation':'java.util.List<String> b=a;b.add("x");a.remove("x")',
        'Assign':'a=java.util.Arrays.asList(args);a.remove("x")',
        'Recreate':'a.add("x");a=new java.util.ArrayList<>();a.clear()',
        'Lambda':'Runnable r=()->a.clear();a.add("x");r.run()',
        'Reference':'Runnable r=a::clear;a.add("x");r.run()',
        'MaybeClear':'a.add("a");if(args.length>0)a.clear();a.remove("a")',
        'BothClear':'a.add("a");if(args.length>0)a.clear();else a.clear();a.remove("a")',
        'FirstLoop':'for(String s:args){a.remove(s);}', 'ResetLoop':'for(String s:args){a.clear();a.add(s);}',
        'ClearInLoop':'for(String s:args){a.clear();a.remove(s);a.add(s);}',
        'EarlyReturn':'if(args.length>0){a.add("x");return;}a.clear()',
        'Suppressed':'//noinspection MismatchedCollectionQueryUpdate' + '\na.clear()',
    }),
    ('Table', 'java.util.Map<String,String> a=new java.util.HashMap<>()', {
        'Clear':'a.clear()', 'Get':'a.get("k")', 'Read':'System.out.println(a.get("a"))',
        'Size':'a.size()', 'Contains':'a.containsKey("k")', 'Keys':'a.keySet()', 'Values':'a.values()',
        'Entries':'a.entrySet()', 'Put':'a.put("x","a")', 'Remove':'a.remove("a")',
        'Conditional':'a.remove("a","b")', 'Replace':'a.replace("x","a")',
        'Iterate':'a.forEach((k,v)->System.out.println(k+v))', 'PutThenGet':'a.put("a","x");a.get("a")',
        'Compute':'a.computeIfAbsent("x",String::trim)', 'Present':'a.computeIfPresent("x",(k,v)->k+v)',
        'Merge':'a.merge("x","y",String::concat)', 'ReplaceAll':'a.replaceAll((k,v)->k+v)',
        'View':'a.keySet().clear()', 'ContainsUsed':'System.out.println(a.containsKey("x"))',
    }),
    ('Copy', 'java.util.List<String> a=new java.util.ArrayList<>(java.util.Arrays.asList(args))', {
        'Read':'a.size()', 'Clear':'a.clear()', 'Add':'a.add("a")', 'ReadClear':'a.clear();a.remove("x")',
    }),
    ('Fixed', 'java.util.List<String> a=java.util.Collections.emptyList()', {
        'Clear':'a.clear()', 'Get':'a.get(0)', 'Add':'a.add("a")', 'Test':'a.isEmpty()',
    }),
]:
    for label, stmt in methods.items():
        BODIES[family + label] = declaration + (';\n' + stmt if stmt else '')

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
