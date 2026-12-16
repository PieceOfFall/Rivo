"""Constructor roots, fields and overloads in Java 8 call hierarchies."""
from pathlib import Path

from . import methods

FILE = Path("src/ct/Holder.java")
SOURCE = """package ct;
class Root { Root() { log(); } void log() {} }
class Zero extends Root { Zero() { hello(); } void hello() {} }
class Single extends Root { Single(String s){ bar(s); } void bar(String text) {} }
class Many extends Root {
    Many(int v) { hello(v); }
    Many(String s) { this(s.length()); }
    void hello(int i) {}
}
class Nested {
    static class Inner { Inner() {} }
    class Inner2 { Inner2(String value) {} }
}
class Holder {
    Single value = new Single("x");
    Holder(){ new Nested.Inner(); }
    static void run(){
        new Root();
        new Zero();
        new Single("test");
        new Many("hi");
        new Holder();
    }
}
class Plain { Root value = new Root(); }
"""


def extend(root):
    methods.extend(root)
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def check(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    assert (root / methods.FILE).read_text(encoding="utf-8") == methods.SOURCE


def cases(root):
    check(root)

    def ask(name, direction="OUTGOING_CALLS", depth=1):
        return "analyze_calls", dict(symbolFqn=name, analysisKind=direction, depth=depth, timeout=60000)

    for cls, params in [("Plain", ""), ("Root", ""), ("Zero", ""), ("Single", "String"), ("Many", "int"),
                        ("Nested.Inner", ""), ("Nested.Inner2", "String"), ("Holder", "")]:
        name = "ct." + cls
        for part in (name, name + "." + name.split(".")[-1]):
            for arg in (["", "()", "(" + params + ")"] if params else ["", "()"]):
                yield ask(part + arg)
    for cls in ["fixture.Store.Session", "fixture.Store.Failure", "fixture.Store.Sender", "fixture.Store.Channel"]:
        for arg in ["", "()", "." + cls.split(".")[-1] + "()"]:
            yield ask(cls + arg)
    for cls in ["ct.Root", "ct.Single(String)", "ct.Single.Single(String)", "ct.Many.Many(int)",
                "ct.Zero", "ct.Plain", "ct.Root.Root()", "ct.Nested.Inner()"]:
        yield ask(cls, "INCOMING_CALLS")
    for name in ("ct.Holder.run", "ct.Plain", "ct.Holder", "ct.Holder.Holder", "fixture.Store.Channel()",
                 "fixture.Store.Store()", "fixture.Store.Failure.Failure()"):
        yield ask(name, depth=3)


def resolution(root):
    check(root)
    for cls in ["ct.Many.Many(String)", "ct.Many.Many(java.lang.String)", "ct.Many.Many(boolean)", "ct.Many.Many(int v)",
                "ct.Single.Single(int)", "ct.Many.Many(String s)", "ct.Plain.Plain(String)", "ct.Root.Root(int)",
                "ct.Holder.run(int)", "ct.Many.hello(boolean)", "ct.Holder.Run", "ct.Holder.Run()",
                "sample.Pipeline.Pipeline(sample.Handler)", "sample.Pipeline.Pipeline(Handler handler)",
                "sample.Pipeline.clean(boolean)", "fixture.Store.Store(java.lang.String)", "fixture.Store.Store(int)",
                "fixture.Store.channel", "fixture.Store.channel()", "fixture.Store.Sender.send(int)",
                "fixture.Store.reader", "sample.Second.Second", "sample.Second.Second()", "ct.Single.Single",
                "ct.Holder.value", "java.util.List.size", "java.lang.String.String(java.lang.String)"]:
        yield "analyze_calls", dict(symbolFqn=cls, analysisKind="OUTGOING_CALLS", depth=0, timeout=60000)
