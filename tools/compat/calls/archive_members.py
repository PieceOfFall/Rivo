"""Check candidates from Java 8 JARs across access, override and size boundaries."""
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from javac.fixture import attach
from .constructor_origins import ask

SOURCE = """package survey;
interface Ticket { void verifyOrderReceipt(int number); }
class Base implements Ticket { public void verifyOrderReceipt(int n) {} }
class Derived extends Base { @Override public void verifyOrderReceipt(int n) {} }
class Twin { public void verifyOrderReceipt(int number) {} }
class Book {
    private void recordCost(String code) {}
    void registerCost(int code) {}
    public void displayCost() {}
}
"""
FILE = Path("src/survey/Ticket.java")
LIBRARY = """package archive;
interface Invoice { void signalInvoiceTotal(int number); }
class Payment implements Invoice { public void signalInvoiceTotal(int n) {} }
class Retail extends Payment { @Override public void signalInvoiceTotal(int n) {} }
class Wholesale { public void signalInvoiceTotal(int number) {} }
class Archive {
    private void recordCost(String code) {}
    void registerCost(int code) {}
    public void displayCost() {}
    private static void hideTotal() {}
}
"""
COUNT = 140


def library():
    pieces = [LIBRARY]
    for i in range(COUNT):
        access = ['private', 'protected', 'public', ''][i % 4]
        pieces.append(f'class Batch{i:03} {{ {access} void auditLedgerBatch(int id) {{}} }}\n')
    return ''.join(pieces)


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding='utf-8')
    with TemporaryDirectory() as tmp:
        src = Path(tmp, 'Invoice.java')
        src.write_text(library(), encoding='utf-8')
        attach(root, [src])


def cases(root):
    assert (root / FILE).read_text(encoding='utf-8') == SOURCE
    with ZipFile(root / 'lib/annotated.jar') as jar:
        assert len(jar.namelist()) == COUNT + 5
    for owner, method, prefix, short in [
        ('survey', 'verifyOrderReceipt', 'verifyOrderRec', 'veOR'),
        ('archive', 'signalInvoiceTotal', 'signalInv', 'siIT'),
    ]:
        for fragment in [method, method + '(int)', prefix, short]:
            for start in ['', owner + '.']:
                yield ask(start + fragment)
    for owner in ['survey.Book', 'archive.Archive']:
        for fragment in ['recordCost', 'recordCost(String)', 'registerCost', 'Cost', 'cost', 'hideTotal']:
            yield ask(owner + '.' + fragment)
    for name in ['auditLedgerBatch', 'auditLedgerBatch(int)', 'auditLedger', 'auLB']:
        yield ask(name)
        yield ask('archive.' + name)
    for number in [0, 1, 2, 3, 96, 132, 139]:
        yield ask(f'archive.Batch{number:03}.auditLedgerBatch(int)')
