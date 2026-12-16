"""Java 8 result consumption and mutations through collection aliases and views."""
from functools import partial

from . import discarded_chains, empty_containers, null_cases

LIBRARY = empty_containers.LIBRARY
BODIES = {}
for family, declaration, methods in [
    ('Set', 'java.util.Set<String> s=new java.util.HashSet<>()', {
        'Add':'s.add("x")', 'AddUsed':'if(s.add("x")) System.out.println(args.length)',
        'Check':'s.isEmpty()', 'Contains':'s.contains("x")', 'Size':'s.size()', 'Hash':'s.hashCode()',
        'Remove':'s.remove("x")', 'RemoveUsed':'if(s.remove("x")) System.out.println(args.length)',
        'Read':'System.out.println(s.contains("x"))', 'ReadAfter':'s.add("x");System.out.println(s.size())',
        'ReadThen':'System.out.println(s.size());s.add("y")',
        'AddEmpty':'s.add("x");s.isEmpty()', 'ClearCheck':'s.clear();s.isEmpty()',
        'AddPrint':'s.add("x");System.out.println(s)', 'Ref':'s.forEach(System.out::println)',
        'Iterator':'System.out.println(s.iterator().hasNext())',
        'Stream':'s.stream().forEach(System.out::print)',
        'AliasRead':'java.util.Collection<String> b=s;s.add("a");System.out.println(b.size())',
        'AliasAdd':'java.util.Collection<String> b=s;s.add("a");b.clear()',
        'AliasClear':'java.util.Collection<String> b=s;s.clear();b.remove("a")',
        'AliasEscaped':'java.util.Collection<String> b=s;bins.Store.fill(b);s.remove("a")',
        'Suppression':'//noinspection RedundantOperationOnEmptyContainer\ns.clear()',
    }),
    ('Queue', 'java.util.Queue<String> q=new java.util.ArrayDeque<>()', {
        'Offer':'q.offer("x")', 'Poll':'q.poll()', 'Peek':'q.peek()', 'Remove':'q.remove()',
        'RemoveKey':'q.remove("x")', 'Clear':'q.clear()', 'Get':'System.out.println(q.peek())',
        'Drain':'q.offer("x");System.out.println(q.poll())', 'Use':'System.out.println(q.offer("a"))',
    }),
    ('Map', 'java.util.Map<String,String> m=new java.util.HashMap<>()', {
        'Empty':'m.isEmpty()', 'Conditional':'m.putIfAbsent("x","y")',
        'PutRead':'System.out.println(m.put("x","v"))',
        'PutClear':'m.put("x","a");m.clear();m.get("x")',
        'ClearThen':'m.clear();m.remove("x")',
        'RemoveUsed':'System.out.println(m.remove("x"))',
        'Default':'System.out.println(m.getOrDefault("k","v"))',
        'Compute':'m.compute("k",(k,v)->k+v)', 'ValuesClear':'m.values().clear()',
        'KeyIter':'for(String key:m.keySet()) System.out.println(key)',
        'EntryRemove':'m.entrySet().remove(null)', 'ContainsKey':'m.containsKey("x")',
        'Present':'m.containsValue("x")', 'NewWithData':'m.putAll(java.util.Collections.singletonMap("x","y"))',
        'AliasRead':'java.util.Map<String,String> b=m;System.out.println(b.get("x"))',
    }),
    ('List', 'java.util.List<String> s=new java.util.ArrayList<>()', {
        'AddAllUsed':'System.out.println(s.addAll(java.util.Arrays.asList(args)))',
        'AddedGet':'s.add("x");System.out.println(s.get(0))',
        'AddThenDiscard':'s.add("x");s.get(0)', 'GetUnknown':'System.out.println(s.get(args.length))',
        'IndexUnknown':'s.remove(args.length)', 'SetIndex':'s.set(1,"a")',
        'Negative':'s.get(-1)', 'Ctor':'java.util.List<String> copy=new java.util.ArrayList<>(s);copy.clear()',
        'Static':'java.util.Collections.reverse(s)', 'Sort':'java.util.Collections.sort(s)',
        'ReadInBranch':'if(s.isEmpty()) s.add("x")', 'Return':'if(args.length>0)return;s.add("x")',
        'Print':'System.out.println(s);s.add("x")', 'Loop':'for(String a:args) s.add(a);s.forEach(System.out::print)',
        'First':'if(args.length>0)s.add("x");s.remove("y")',
        'Captured':'Runnable r=()->s.add("x");r.run();s.clear()',
        'FillAndCheck':'bins.Store.fill(s);s.clear();s.size()',
    }),
]:
    for label, stmt in methods.items():
        BODIES[family + label] = declaration + ';\n' + stmt

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
