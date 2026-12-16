"""Java 8 call hierarchy over source, SDK and a compiled-only dependency."""
from pathlib import Path

from navigation import library_docs, sdk_docs

FILE = Path("src/sample/Pipeline.java")
SOURCE = """package sample;
import fixture.Store;
import java.util.*;
import java.util.function.Function;

interface Handler {
    String apply(String value);
}
class First implements Handler {
    public String apply(String value) { return value.trim(); }
}
class Second extends First {
    public String apply(String value) { return super.apply(value).toUpperCase(Locale.ROOT); }
}
class Pipeline {
    final Handler handler;
    Pipeline() { this(new First()); }
    Pipeline(Handler handler) { this.handler = handler; }
    static String clean(String s) { return s.trim(); }
    static String clean(int n) { return clean(Integer.toString(n)); }
    static String combine(String... parts) { return String.join("/", parts); }
    String process(String s) {
        String t = handler.apply(clean(s));
        return combine(clean(1), t, clean(s));
    }
    String batch(List<String> items) {
        return items.stream().map(Pipeline::clean).map(handler::apply)
                .reduce("", (x, y) -> combine(x, y));
    }
    String run(Store store, String input) throws Exception {
        Store.Reader reader = Store::read;
        Function<String,String> format = this::process;
        String result = reader.read(store.count());
        return format.apply(input) + process(store.label()) + Store.read(result);
    }
    String recurse(int count) {
        return count > 0 ? recurse(count - 1) : process("done");
    }
    void caller() throws Exception {
        Pipeline p = new Pipeline(new Second());
        p.process("one");
        p.run(new Store(), "two");
        p.batch(Arrays.asList("a","b"));
        p.recurse(3);
        new Pipeline().process("three");
    }
}
"""


def extend(root):
    library_docs.extend(root)
    sdk_docs.extend(root)
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    for module in (library_docs, sdk_docs):
        assert (root / module.FILE).read_text(encoding="utf-8") == module.SOURCE
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE

    def probe(name, direction="OUTGOING_CALLS", depth=1, **kw):
        return "analyze_calls", dict(symbolFqn=name, analysisKind=direction, depth=depth, **kw)

    for owner in ("Standard.use", "LibraryUse.use", "Handler.apply", "First.apply", "Second.apply",
                  "Pipeline", "Pipeline()", "Pipeline(Handler)", "Pipeline.clean(int)",
                  "Pipeline.clean(String)", "Pipeline.combine", "Pipeline.batch", "Pipeline.process",
                  "Pipeline.run", "Pipeline.recurse", "Pipeline.caller"):
        for direction in ["OUTGOING_CALLS", "INCOMING_CALLS"]:
            yield probe("sample." + owner, direction, 2)

    for method in ("Store", "Store()", "Store(String)", "Store.read", "Store.read(int)",
                   "Store.read(java.lang.String)", "Store.open", "Store.close", "Store.label",
                   "Store.channel", "Store.group", "Store.Session.run", "Store.Sender.send",
                   "Store.Channel.send", "Store.Reader.read"):
        yield probe("fixture." + method, "INCOMING_CALLS")

    for method in ("lang.String.trim", "lang.String.substring(int)", "lang.Integer.parseInt(String)",
                   "io.PrintStream.println(java.lang.String)", "util.List.get", "util.ArrayList.add",
                   "util.ArrayList.add(E)", "util.Collections.sort", "util.Collection.stream",
                   "util.Map.Entry.getKey", "util.Optional.orElse"):
        yield probe("java." + method, "INCOMING_CALLS")

    for opts in [dict(depth=0), dict(depth=1, maxChildren=1), dict(depth=3, maxChildren=2),
                 dict(depth=2, maxNodes=4), dict(depth=1, childOffset=1, maxChildren=3),
                 dict(depth=3, treePath=["sample.Pipeline.caller()", "sample.Pipeline.process(java.lang.String)"])]:
        yield probe("sample.Pipeline.caller", **opts)


def paths(root):
    req = list(cases(root))
    for n in [0, 36, 51, 53]:
        name, args = req[n]
        yield name, dict(args, timeout=60000)

    def ask(name, depth=1, direction="OUTGOING_CALLS", **kwargs):
        return "analyze_calls", dict(symbolFqn=name, analysisKind=direction, depth=depth, **kwargs)

    for name in ["sample.Pipeline.Pipeline", "sample.Pipeline.Pipeline()", "sample.Pipeline.Pipeline(Handler)",
                 "sample.Pipeline.<init>", "sample.First", "sample.Second()", "sample.Second.Second()",
                 "fixture.Store.Store", "fixture.Store.Store(String)", "fixture.Store.Channel",
                 "fixture.Store.Channel()", "fixture.Store.Channel.Channel()", "fixture.Store.Session",
                 "sample.LibraryUse", "java.lang.Object", "sample.Pipeline(Handler)"]:
        yield ask(name)
    for path in [["sample.Pipeline()"], ["sample.Pipeline(Handler)"], ["sample.Pipeline.run(Store, String)"],
                 ["sample.Pipeline.run(Store,String)"], ["sample.Pipeline.process(String)"],
                 ["sample.Pipeline()", "sample.Pipeline(Handler)"]]:
        yield ask("sample.Pipeline.caller", treePath=path)
    for name in ["Standard.use", "LibraryUse.use", "Pipeline.process", "Pipeline.caller",
                 "Pipeline.batch", "Pipeline.run", "Pipeline.recurse"]:
        yield ask("sample." + name, depth=1)
    for name in ["First.apply", "Second.apply", "Handler.apply", "Pipeline.clean(int)", "Pipeline.clean(String)",
                 "Pipeline.run", "Pipeline.recurse", "Pipeline.process"]:
        yield ask("sample." + name, depth=1, direction="INCOMING_CALLS")
    for depth in [2, 3, 4, 6]:
        for direction in ["INCOMING_CALLS", "OUTGOING_CALLS"]:
            yield ask("sample.Pipeline.recurse", depth, direction)
