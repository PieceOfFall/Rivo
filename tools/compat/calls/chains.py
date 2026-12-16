"""Java 8 virtual calls through more than one level of declarations."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/dispatch/Clients.java")
SOURCE = """package dispatch;
interface Base { void act(); }
interface Contract extends Base { @Override void act(); }
interface Alias extends Base {}
interface Parallel { void act(); }
class Parent implements Contract {
    @Override public void act() { work(); }
    void work() {}
}
class Child extends Parent {
    @Override public void act() { super.act(); }
}
class Tip extends Child {
    @Override public void act() { super.act(); super.act(); }
}
class Diamond implements Alias, Contract {
    @Override public void act() { notifyDone(); }
    void notifyDone() {}
}
class Many implements Contract, Parallel {
    @Override public void act() {}
}
class Two implements Base, Parallel {
    @Override public void act() {}
}
class Independent {
    public void act() {}
}
class Clients {
    void base(Base b) { b.act(); }
    void contract(Contract c) { c.act(); }
    void alias(Alias a) { a.act(); }
    void parallel(Parallel p) { p.act(); }
    void parent(Parent p) { p.act(); }
    void child(Child c) { c.act(); }
    void leaf(Tip t) { t.act(); }
    void diamond(Diamond d) { d.act(); }
    void many(Many m) { m.act(); }
    void two(Two t) { t.act(); }
    void plain(Independent x) { x.act(); }
    void mixed(Parent p, Child c, Tip t, Base b) { p.act(); c.act(); t.act(); b.act(); }
    void repeated(Tip t) { t.act(); t.act(); }
    void methodRef(Child c) { Runnable r = c::act; }
}
"""


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for name in ["Base", "Contract", "Parallel", "Parent", "Child", "Tip",
                 "Diamond", "Many", "Two", "Independent"]:
        for direction in ["INCOMING_CALLS", "OUTGOING_CALLS"]:
            for depth in [1, 2]:
                yield ask("dispatch." + name + ".act", depth, direction)
    for name in ["base", "contract", "alias", "parallel", "parent", "child",
                 "leaf", "diamond", "many", "two", "plain", "mixed", "repeated", "methodRef"]:
        yield ask("dispatch.Clients." + name, 2)
