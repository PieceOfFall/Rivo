"""Method display, exact overload selection and traversal with long parameter lists."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/arity/Endpoint.java")
SOURCE = """package arity;
import java.util.Map;
class Endpoint {
    Endpoint(String a, int b, int c, int d, int e, int f, int g, int h) { flush(); }
    void seven(String a, int b, int c, int d, int e, int f, int g) { flush(); }
    void eight(String a, int b, int c, int d, int e, int f, int g, long last) { flush(); }
    void nine(Map<String, Integer> a, int b, int c, int d, int e, int f, int g, int h, int... tail) {
        flush();
    }
    void flush() {}
    void send(int a, int b, int c, int d, int e, int f, int g, long h) { flush(); }
    void send(int a, int b, int c, int d, int e, int f, int g, String h) { seven(h,1,2,3,4,5,6); }
    void run() {
        eight("hi",1,2,3,4,5,6,7);
        send(1,2,3,4,5,6,7,8L);
        send(1,2,3,4,5,6,7,"hi");
    }
}
"""


def extend(root):
    (root / FILE).parent.mkdir(exist_ok=True, parents=True)
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for method in [
        "Endpoint", "seven", "eight", "nine", "run", "flush", "send",
        "send(int,int,int,int,int,int,int,long)", "send(int,int,int,int,int,int,int,String)",
        "send(int, int, int, int, int, int, int, long)",
        "send(int, int, int, int, int, int, int, String)",
        "send(int, int, int, int, int, int, int, java.lang.String)",
        "send(int, int, int, int, int, int, int, ...)",
        "eight(String,int,int,int,int,int,int,long)", "eight(String,int,int,int,int,int,int,...)",
    ]:
        for direction in ("INCOMING_CALLS", "OUTGOING_CALLS"):
            yield ask("arity.Endpoint." + method, 1, direction)
    for path in [
        "arity.Endpoint.eight(String, int, int, int, int, int, int, ...)",
        "arity.Endpoint.eight(String, int, int, int, int, int, int, long)",
        "arity.Endpoint.send(int, int, int, int, int, int, int, ...)",
    ]:
        tool, args = ask("arity.Endpoint.run", 1)
        yield tool, dict(args, treePath=[path])
    for path in [
        "com.sun.tools.corba.se.logutil.Input(String)",
        "com.sun.tools.sjavac.JavacState.compareWithMakefileList(File)",
        "com.sun.tools.sjavac.server.JavacServer.fork(String, String, String, int, int, PrintStream, String, ...)",
    ]:
        tool, args = ask("java.lang.String.trim", 1, "INCOMING_CALLS")
        yield tool, dict(args, treePath=[path])
