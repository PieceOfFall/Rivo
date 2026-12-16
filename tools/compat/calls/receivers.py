"""Which incoming references IDEA repeats when inspecting an overridden contract."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/receivers/Caller.java")
SOURCE = """package receivers;
interface Ancestor { void finish(); }
interface API extends Ancestor { @Override void finish(); }
interface Left extends API {}
interface Right extends API { @Override void finish(); }
class Base implements API {
    @Override public void finish() {}
    void implicit() { finish(); }
    void explicit() { this.finish(); }
    void another(Base value) { value.finish(); }
    void mixed(Base value) { finish(); this.finish(); value.finish(); }
    void ref() { Runnable action = this::finish; }
    class Nested {
        void outer() { finish(); }
        void qualified() { Base.this.finish(); }
    }
}
class Child extends Base {
    void inherit() { finish(); }
    void self() { this.finish(); }
    void parent() { super.finish(); }
}
class Derived extends Base {
    @Override public void finish() { super.finish(); }
    void local() { finish(); }
    void self() { this.finish(); }
    void peer(Derived value) { value.finish(); }
}
class Caller {
    void ancestor(Ancestor a) { a.finish(); }
    void api(API a) { a.finish(); }
    void left(Left a) { a.finish(); }
    void right(Right a) { a.finish(); }
    void base(Base a) { a.finish(); }
    void child(Child a) { a.finish(); }
    void derived(Derived a) { a.finish(); }
}
"""


def extend(root):
    (root / FILE).parent.mkdir(parents=True)
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for owner in ["Ancestor", "API", "Right", "Base", "Derived"]:
        for depth in [1, 2]:
            yield ask("receivers." + owner + ".finish", depth, "INCOMING_CALLS")
    for owner, method in [("Base", "implicit"), ("Base", "explicit"),
                          ("Base", "mixed"), ("Base", "ref"), ("Base.Nested", "outer"),
                          ("Base.Nested", "qualified"), ("Child", "inherit"), ("Child", "self"),
                          ("Child", "parent"), ("Derived", "local"), ("Derived", "self"),
                          ("Derived", "peer"), ("Caller", "base"), ("Caller", "child")]:
        yield ask("receivers." + owner + "." + method, 2)
