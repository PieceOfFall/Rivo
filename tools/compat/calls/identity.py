"""Contrast construction and ordinary methods that share a Java name."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/actions/Fetch.java")
SOURCE = """package actions;
class Fetch {
    Fetch() { constructed(); }
    Fetch(int n) { numbered(); }
    void Fetch() { requested(); }
    void Fetch(String s) { stored(); }
    void constructed() {}
    void numbered() {}
    void requested() {}
    void stored() {}
}
class Users {
    Fetch onlyNew() { return new Fetch(); }
    void onlyCall(Fetch f) { f.Fetch(); }
    void both() { Fetch f = new Fetch(); f.Fetch(); }
    void reverse(Fetch f) { f.Fetch(); new Fetch(); }
    void different(Fetch f) { f.Fetch("a"); new Fetch(7); }
    void many(Fetch f) { f.Fetch(); f.Fetch(); new Fetch(); }
}
class Memo {
    void Memo() { written(); }
    void written() {}
}
class Memos {
    void run() { Memo m = new Memo(); m.Memo(); }
}
"""


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for direction in ["INCOMING_CALLS", "OUTGOING_CALLS"]:
        for owner in ["Fetch", "Memo"]:
            for name in [owner, owner + "." + owner]:
                for params in ["", "()", "(int)", "(String)", "(java.lang.String)"]:
                    yield ask("actions." + name + params, 1, direction)
    for name in ["onlyNew", "onlyCall", "both", "reverse", "different", "many"]:
        yield ask("actions.Users." + name, 2)
    yield ask("actions.Memos.run", 2)
    for name in ["both", "reverse", "onlyCall"]:
        tool, args = ask("actions.Users." + name, 1)
        yield tool, dict(args, treePath=["actions.Fetch()"])
