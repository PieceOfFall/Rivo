"""Java 8 operations on freshly created, aliased and escaped collections."""
from functools import partial

from . import discarded_chains, null_cases

LIBRARY = {
    "bins/Store.java": """package bins;
public final class Store {
    public static class ArrayList<T> extends java.util.ArrayList<T> {
        public ArrayList(T item) { add(item); }
    }
    public static void fill(java.util.Collection<String> items) { items.add("filled"); }
    public static boolean touch(String input) { return input.isEmpty(); }
}
"""
}

BODIES = {
    'Capacity': 'new java.util.ArrayList<String>(4).clear()',
    'VariableCapacity': 'new java.util.ArrayList<String>(args.length).clear()',
    'CapacityMap': 'new java.util.HashMap<String,String>(2,0.5f).get("a")',
    'Sorted': 'new java.util.TreeSet<String>(String.CASE_INSENSITIVE_ORDER).remove("a")',
    'SortedMap': 'new java.util.TreeMap<String,String>(String.CASE_INSENSITIVE_ORDER).get("b")',
    'WithValues': 'new java.util.ArrayList<>(java.util.Arrays.asList(args)).clear()',
    'WithEmpty': 'new java.util.ArrayList<String>(java.util.Collections.emptyList()).clear()',
    'WithMap': 'new java.util.HashMap<String,String>(java.util.Collections.singletonMap("a","b")).get("a")',
    'OwnType': 'new bins.Store.ArrayList<String>("seed").clear()',
    'InitType': 'new java.util.ArrayList<String>() {{ add("seed"); }}.clear()',
    'Factory': 'java.util.Collections.emptyList().contains("x")',
    'FactoryMap': 'java.util.Collections.emptyMap().get("x")',
    'Arrays': 'java.util.Arrays.asList().contains("x")',
    'Paren': '(new java.util.ArrayList<String>()).clear()',
    'Suppressed': '//noinspection RedundantOperationOnEmptyContainer\nnew java.util.HashMap<String,String>().get("x")',
    'Used': 'System.out.println(new java.util.HashMap<String,String>().get("x"))',
    'UsedBool': 'System.out.println(new java.util.HashSet<String>().contains("x"))',
    'Mutate': 'new java.util.ArrayList<String>().add("x")',
    'Concurrent': 'new java.util.concurrent.ConcurrentHashMap<String,String>().get("x")',
    'ConcurrentSet': 'new java.util.concurrent.CopyOnWriteArraySet<String>().contains("x")',
    'Weak': 'new java.util.WeakHashMap<String,String>().remove("x")',
    'Identity': 'new java.util.IdentityHashMap<String,String>().clear()',
    'Linked': 'new java.util.LinkedList<String>().remove("x")',
    'Tree': 'new java.util.TreeMap<String,String>().replace("x","y")',
    'Queue': 'new java.util.ArrayDeque<String>().poll()',
    'Priority': 'new java.util.PriorityQueue<String>().peek()',
    'Stack': 'new java.util.Stack<String>().pop()',
    'Vector': 'new java.util.Vector<String>().clear()',
}

for family, constructor, methods in [
    ('List', 'java.util.ArrayList<String>()', {
        'Clear':'clear()', 'Remove':'remove("x")', 'RemoveIndex':'remove(0)',
        'Contains':'contains("a")', 'ContainsAll':'containsAll(java.util.Arrays.asList(args))',
        'Index':'indexOf("a")', 'Last':'lastIndexOf("a")', 'Get':'get(0)', 'Set':'set(0,"x")',
        'Sort':'sort(null)', 'ForEach':'forEach(System.out::print)',
        'RemoveIf':'removeIf(String::isEmpty)', 'ReplaceAll':'replaceAll(String::trim)',
        'RetainAll':'retainAll(java.util.Arrays.asList(args))', 'RemoveAll':'removeAll(java.util.Arrays.asList(args))',
        'AddAll':'addAll(java.util.Arrays.asList(args))', 'Empty':'isEmpty()', 'Size':'size()',
        'Iterator':'iterator()', 'Array':'toArray()', 'Stream':'stream()', 'String':'toString()',
    }),
    ('Map', 'java.util.HashMap<String, String>()', {
        'Clear':'clear()', 'Get':'get("a")', 'Default':'getOrDefault("a","b")',
        'ContainsKey':'containsKey("x")', 'ContainsValue':'containsValue("x")',
        'Remove':'remove("x")', 'ConditionalRemove':'remove("x","y")',
        'Replace':'replace("x","z")', 'ConditionalReplace':'replace("x","y","z")',
        'ReplaceAll':'replaceAll((k,v) -> v.trim())', 'ForEach':'forEach((k,v) -> System.out.println(k))',
        'Compute':'compute("x",(k,v) -> "x")', 'Absent':'computeIfAbsent("x",String::trim)',
        'Present':'computeIfPresent("x",(k,v) -> v.trim())', 'Merge':'merge("x","y",String::concat)',
        'Put':'put("x","y")', 'PutAbsent':'putIfAbsent("x","y")',
        'Empty':'isEmpty()', 'Size':'size()', 'Entries':'entrySet()', 'Keys':'keySet()', 'Values':'values()',
    }),
]:
    for action, call in methods.items():
        BODIES[family + action] = f"new {constructor}.{call}"

for label, statement in {
    'Clear':'a.clear()', 'Remove':'a.remove("a")', 'Test':'System.out.println(a.contains("a"))',
    'Size':'System.out.println(a.size())', 'Bare':'a.isEmpty()', 'Repeated':'a.clear();a.clear()',
    'AfterAdd':'a.add("x");a.clear()', 'BeforeAdd':'a.clear();a.add("x")',
    'Conditional':'if (args.length>0) a.add("x");a.clear()',
    'Reset':'a.add("x");a.clear();a.remove("x")', 'Loop':'for(String s:args){a.clear();a.add(s);}',
    'Escaped':'bins.Store.fill(a);a.clear()', 'Alias':'java.util.List<String> b=a;b.add("x");a.clear()',
    'Branch':'if (args.length>0) a.clear()', 'MethodRef':'a.forEach(System.out::print)',
}.items():
    BODIES['Local' + label] = 'java.util.List<String> a=new java.util.ArrayList<>();' + statement

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
