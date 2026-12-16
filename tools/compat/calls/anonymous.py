"""Which calls belong to anonymous Java 8 classes and enum constants?"""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/callbacks/Queue.java")
SOURCE = (Path(__file__).resolve().parents[3] / 'tests/fixtures/jvm/Queue.java').read_text(encoding='utf-8')


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for owner in ["Queue", "Phase", "Phase.TWO", "Queue.first", "Queue.1", "Queue$1"]:
        for name in ["accept", "report", "logOnlyHere", "localOnly"]:
            yield ask("callbacks." + owner + "." + name)
    for name in ["logOnlyHere", "callbacks.logOnlyHere", "callbacks.accept",
                 "callbacks.Queue.localOnly()", "callbacks.Queue.accept(int)"]:
        yield ask(name)
    for direction in ["INCOMING_CALLS", "OUTGOING_CALLS"]:
        for name in ["Action.accept", "Queue.record", "Queue.flush", "Queue.dispatch", "Queue.direct",
                     "Queue.deferred", "Queue.send", "Phase.start"]:
            for depth in [1, 2]:
                yield ask("callbacks." + name, depth, direction)

def targets(root):
    """Separate exact symbol lookup from anonymous method presentation."""
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for owner, methods in [
        ("Queue", ["logOnlyHere", "localOnly", "accept"]),
        ("Phase", ["report", "accept"]),
    ]:
        for name in methods:
            params = "()" if name == "localOnly" else "(int)"
            for prefix in ["", "callbacks.", owner + ".", "callbacks." + owner + ".",
                           "callbacks.Action.", "callbacks." + owner + ".1."]:
                for suffix in ["", params]:
                    yield ask(prefix + name + suffix, 1)
            for prefix in ["callbacks." + owner + ".", "unrelated." + owner + "."]:
                for suffix in ["(long)", "(java.lang.String)"]:
                    yield ask(prefix + name + suffix)
    for name in ["logOnlyHer", "callbacks.Queue.logOnlyHer", "localOnl", "callbacks.Queue.localOn",
                 "callbacks.Phase.repor", "callbacks.repor", "callbacks.Queue.logOnlyHere()",
                 "callbacks.Queue.localOnly(int)", "callbacks.Phase.TWO.report(int)"]:
        yield ask(name)
    for name in ["callbacks.Queue.accept(int)", "callbacks.Phase.accept(int)",
                 "callbacks.Queue.logOnlyHere(int)", "callbacks.Queue.localOnly()", "callbacks.Phase.report"]:
        yield ask(name, 2)
        yield ask(name, 2, "INCOMING_CALLS")
    for method, path in [("Action.accept", "anonymous Phase.accept(int)"),
                         ("Action.accept", "anonymous Action.accept(int)"),
                         ("Queue.direct", "anonymous Action.accept(int)"),
                         ("Queue.direct", "anonymous Action.localOnly()")]:
        name, args = ask("callbacks." + method, 2)
        yield name, dict(args, treePath=[path])
