"""Constructors and nested paths in the unnamed Java package."""
from pathlib import Path

from .constructor_origins import ask

FILES = {
    Path("src/Invoice.java"): """class Invoice {
    Invoice(String id) { save(); }
    void save() {}
    void update() { save(); }
    static class Tax {
        Tax(Invoice i) { i.save(); }
    }
}
class Ledger {
    void issue() {
        Invoice i = new Invoice("x");
        new Invoice.Tax(i);
        i.update();
    }
}
""",
    Path("src/ops/Notice.java"): """class Notice {
    Notice(int id) { send(); }
    void send() {}
    static Notice report() { return new Notice(1); }
}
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
        "Invoice", "Invoice(String)", "Invoice.Invoice", "Invoice.Invoice(String)",
        "Invoice.save", "Invoice.update", "Invoice.Tax", "Invoice.Tax.Tax",
        "Ledger.issue", "Notice", "Notice.Notice", "Notice.send", "Notice.report",
    ]:
        yield ask(symbol, 1, "INCOMING_CALLS")
        yield ask(symbol, 1)
    for path in [
        "Invoice(String)", "Invoice.Invoice(String)", "Invoice.Tax(Invoice)",
        "Invoice.Tax.Tax(Invoice)",
    ]:
        name, args = ask("Ledger.issue", 1)
        yield name, dict(args, treePath=[path])
