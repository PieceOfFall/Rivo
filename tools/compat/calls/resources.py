"""Separate implicit resource cleanup from dispatch through AutoCloseable."""
from pathlib import Path

from binary_cases import attach
from .constructor_origins import ask

FILE = Path("src/cleanup/Handles.java")
SOURCE = """package cleanup;
import fixture.Store;

interface Sink extends AutoCloseable {
    @Override void close();
}
class Handle implements AutoCloseable {
    @Override public void close() { flush(); }
    static void flush() {}
}
class Writer implements Sink {
    @Override public void close() { commit(); }
    static void commit() {}
}
class Unrelated {
    public void close() {}
}
class Handles {
    void explicit(Handle h) { h.close(); }
    void inherited(Sink s) { s.close(); }
    void virtual(AutoCloseable a) throws Exception { a.close(); }
    void implicit() { try (Handle h = new Handle()) {} }
    void both() { try (Handle h = new Handle()) { h.close(); } }
    void two() { try (Handle a = new Handle(); Handle b = new Handle()) {} }
    void receive(Handle a) { try (Handle h = a) { Handle.flush(); } }
    void protocol() { try (Sink s = new Writer()) {} }
    void writer() { try (Writer w = new Writer()) { w.close(); } }
    void methodRef(Handle h) { Runnable r = h::close; r.run(); }
    void callback(Handle h) { Runnable r = () -> h.close(); r.run(); }
    void independent(Unrelated a) { a.close(); }
    void jarCall(Store a) throws Exception { a.close(); }
    void jarResource() throws Exception { try (Store a = new Store()) {} }
    void jarBoth() throws Exception { try (Store a = new Store()) { a.close(); } }
    void jarPair(Store a) throws Exception { a.close(); a.close(); }
}
"""


def extend(root):
    attach(root)
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for symbol in ["cleanup.Sink.close", "cleanup.Handle.close", "cleanup.Writer.close",
                   "cleanup.Unrelated.close", "fixture.Store.close", "cleanup.Handle.flush",
                   "cleanup.Writer.commit"]:
        for direction in ["INCOMING_CALLS", "OUTGOING_CALLS"]:
            for depth in [1, 2]:
                yield ask(symbol, depth, direction)
    for method in ["explicit", "inherited", "virtual", "implicit", "both", "two", "receive",
                   "protocol", "writer", "methodRef", "callback", "independent", "jarCall",
                   "jarResource", "jarBoth", "jarPair"]:
        yield ask("cleanup.Handles." + method, 1)
        yield ask("cleanup.Handles." + method, 2)
