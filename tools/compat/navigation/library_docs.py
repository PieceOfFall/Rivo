"""Java 8 quick documentation for usages of a library distributed only as a JAR."""
from pathlib import Path

from binary_cases import attach

FILE = Path("src/sample/LibraryUse.java")
SOURCE = """package sample;
import fixture.Store;
import fixture.Store.Failure;
import fixture.Store.Session;
import fixture.Store.Channel;
import static fixture.Store.read;
import static fixture.Store.group;

class LibraryUse {
    Store first = new Store();
    Store second;
    String use(Store store, Session<Failure> session) throws Exception {
        Store.open();
        store.fail();
        store.crash();
        store.close();
        store.count();
        store.label();
        Store.read(1);
        Store.read("name");
        read("key");
        group("x", 1, 2);
        Store.readAll();
        Store.channel().send();
        session.run();
        session.check(new Failure());
        Store.raise(new Failure());
        Channel channel = new Channel();
        channel.send();
        Store.Reader reader = Store::read;
        try (Store value = new Store("file")) {
            return fixture.Store.read(1);
        }
    }
}
"""
PROBES = [
    (2, "Store"), (3, "Failure"), (4, "Session"), (5, "Channel"),
    (6, "read"), (7, "group"), (10, "Store"), (10, "new Store", 4), (11, "Store"),
    (12, "Store"), (12, "Session"), (12, "Failure"), (13, "Store"), (13, "open"),
    (14, "fail"), (15, "crash"), (16, "close"), (17, "count"), (18, "label"),
    (19, "read"), (20, "read"), (21, "read"), (22, "group"), (23, "readAll"),
    (24, "channel"), (24, "send"), (25, "run"), (26, "check"), (26, "Failure"),
    (27, "raise"), (28, "Channel"), (28, "new Channel", 4), (29, "send"),
    (30, "Reader"), (30, "::read", 2), (31, "new Store", 4), (32, "Store"), (32, "read"),
]


def extend(root):
    attach(root)
    with (root / FILE).open("x", encoding="utf-8") as source:
        source.write(SOURCE)


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    lines = SOURCE.splitlines()
    for line, anchor, *offset in PROBES:
        column = lines[line - 1].index(anchor) + 1 + (offset[0] if offset else 0)
        yield "get_symbol_info", dict(filePath=str(FILE), line=line, column=column)
