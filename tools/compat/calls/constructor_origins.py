"""Trace method bodies and verify source and class-file locations on JDK 8."""
from pathlib import Path

FILE = Path("src/member/Envelope.java")
SOURCE = """package member;
class Envelope {
    Envelope() { create(); }
    void Envelope() { label(); }
    void Envelope(String text) { store(); }
    void create() {}
    void label() {}
    void store() {}
}
class Packet {
    Packet() { send(); }
    Packet(String text) { save(); }
    void send() {}
    void save() {}
}
class Visit {
    void invoke() {
        Envelope mail = new Envelope();
        mail.Envelope();
        mail.Envelope("inbox");
        new Packet();
        new Packet("abc");
    }
}
"""

SDK = {
    "java.lang.Object": "getClass()",
    "java.util.concurrent.TimeUnit": "toMillis(long)",
    "java.nio.file.AccessMode": "values()",
    "java.lang.annotation.ElementType": "valueOf(String)",
    "java.util.concurrent.RecursiveTask": "compute()",
    "java.util.concurrent.ForkJoinTask": "get()",
    "java.io.InputStream": "read()",
    "java.io.OutputStream": "write(int)",
    "java.net.Authenticator": "getRequestingHost()",
    "java.net.URLStreamHandler": "openConnection(URL)",
    "java.awt.event.FocusAdapter": "focusGained(FocusEvent)",
    "java.awt.event.MouseAdapter": "mouseClicked(MouseEvent)",
    "java.util.TimerTask": "cancel()",
    "java.lang.AbstractMethodError": "getMessage()",
    "java.util.Properties": "getProperty(String)",
}


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def ask(name, depth=0, direction="OUTGOING_CALLS"):
    return "analyze_calls", dict(symbolFqn=name, analysisKind=direction,
                                 depth=depth, timeout=60000)


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for owner, method in SDK.items():
        name = owner.rsplit(".", 1)[-1]
        for suffix in ["", "()", "." + name, "." + name + "()", "." + method]:
            yield ask(owner + suffix)
    for direction in ["OUTGOING_CALLS", "INCOMING_CALLS"]:
        for name in ["Envelope", "Packet"]:
            for prefix in [name, name + "." + name]:
                for parameters in ["", "()", "(String)", "(java.lang.String)"]:
                    yield ask("member." + prefix + parameters, 1, direction)
    yield ask("member.Visit.invoke()", 2)
