"""SDK references through generated RMI stubs and shadowed API names."""
from pathlib import Path

from .constructor_origins import ask

FILES = {
    Path("src/client/Use.java"): """package client;
interface Sink extends AutoCloseable { void close(); }
class Writer implements Sink {
    public void close() {}
    public void close(String reason) {}
}
class FileSink implements java.io.Closeable { public void close() {} }
class Unrelated { public void close() {} }
class Use {
    void call(Writer writer) { writer.close(); }
    void api(javax.management.remote.rmi.RMIConnection connection) throws Exception {
        connection.getDefaultDomain(null);
    }
}
""",
    Path("src/shadow/Own.java"): """package shadow;
interface AutoCloseable { void close(); }
class Own implements AutoCloseable { public void close() {} }
class Read { void call(Own target) { target.close(); } }
""",
}


def extend(root):
    for path, text in FILES.items():
        (root / path).parent.mkdir(exist_ok=True, parents=True)
        (root / path).write_text(text, encoding="utf-8")


def cases(root):
    for path, text in FILES.items():
        assert (root / path).read_text(encoding="utf-8") == text
    for symbol in [
        "client.Sink.close", "client.Writer.close()", "client.Writer.close(String)",
        "client.FileSink.close", "client.Unrelated.close", "shadow.Own.close",
        "java.lang.AutoCloseable.close", "java.lang.AutoCloseable.close()",
        "shadow.AutoCloseable.close", "shadow.AutoCloseable.close()",
        "AutoCloseable.close()", "java.io.Closeable.close",
    ]:
        yield ask(symbol, 1, "INCOMING_CALLS")
        yield ask(symbol)
    for method in ["getDefaultDomain", "getConnectionId", "getDomains",
                   "addNotificationListeners", "fetchNotifications", "getMBeanCount",
                   "getAttribute", "getAttributes", "isRegistered", "invoke"]:
        yield ask("javax.management.remote.rmi.RMIConnection." + method, 1, "INCOMING_CALLS")
    for symbol in ["client.Use.call", "client.Use.api", "shadow.Read.call"]:
        yield ask(symbol, 1)
