"""Exercise full names, abbreviations and fallback candidates on JDK 8."""
from pathlib import Path
from . import constructors

FILE = Path('src/dispatch/Shop.java')
SOURCE = """package dispatch;
class Catalog {
    Catalog() {}
    String openCart(String name) { return name.trim(); }
    String openCart(int id) { return openCart("cart"); }
    void openCartLater(String name) { openCart(name); }
    void closeCart() { openCart(1); }
    static class Entry { int getCode() { return 0; } }
}
class RemoteCatalog {
    RemoteCatalog() {}
    String openCart() { return "remote"; }
    void reopenCart() { openCart(); }
    static class Entry { int getCode() { return 1; } }
}
class CatalogService {
    void openCart() { new Catalog().closeCart(); }
}
class Shop {
    void checkout(Catalog c) { c.closeCart(); }
}
"""

PROBES = """
dispatch.Catalog
dispatch.Catalog.Catalog
dispatch.Catalog.openCart
dispatch.Catalog.openCart()
dispatch.Catalog.openCart(int)
dispatch.Catalog.openCart(String)
dispatch.Catalog.openCart(java.lang.String)
dispatch.Catalog.openCart(boolean)
dispatch.Catalog.openCart(int id)
dispatch.Catalog.openCart( int )
dispatch.Catalog.openCartLater
dispatch.Catalog.open
dispatch.Catalog.OpenCart
dispatch.Catalog.oc
dispatch.Catalog.oC
dispatch.Catalog.clo
dispatch.RemoteCatalog.openCart()
dispatch.CatalogService.openCart()
dispatch.Catalog.Entry.getCode
dispatch.RemoteCatalog.Entry.getCode
dispatch.Catalog.Entry.getCode()
dispatch.Catalog$Entry.getCode
dispatch.Catalog.Entry
dispatch.CatalogService
dispatch.Shop
dispatch.Shop.checkout(Catalog)
Catalog.openCart
Catalog.openCart(String)
Catalog.openCart(boolean)
Catalog.open
CatalogService.openCart
openCart
openCart()
openCart(int)
openCart(String)
openCart(java.lang.String)
OpenCart
oCL
ct.Root
ct.Root()
ct.Root.Root
ct.Root.Root()
ct.Root.log
ct.Root.lo
ct.Zero
ct.Zero.Zero
ct.Zero.Zero()
ct.Single
ct.Single.Single
java.util.Map.Entry.getKey
java.util.Map.Entry.getKey()
java.util.Map.Entry.getValue
java.util.Map.Entry.setValue
java.util.Map.Entry.setValue(V)
java.util.TreeMap.Entry.getKey
java.lang.reflect.Constructor.getRoot
java.lang.reflect.Constructor.getRoot()
java.lang.reflect.Method.getRoot
java.lang.Object
java.lang.Object.Object()
java.lang.String.trim
java.lang.String.Trim
java.lang.String.substring(int)
java.lang.String.substring
java.lang.String.subs
java.lang.String.length
sample.Pipeline.clean(int)
sample.Pipeline.clean(String)
sample.Pipeline.clean(java.lang.String)
sample.Pipeline.clean(boolean)
sample.Pipeline.clean
sample.Pipeline.process
sample.Pipeline.PROCESS
sample.Pipeline.proc
sample.Pipeline.combine(String...)
sample.Pipeline.combine(String[])
fixture.Store.read(int)
fixture.Store.Reader.read
fixture.Store.Session
fixture.Store.Channel.Channel()
""".strip().splitlines()


def extend(root):
    constructors.extend(root)
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding='utf-8')


def lookup(root, probes):
    assert (root / FILE).read_text(encoding='utf-8') == SOURCE
    for name in probes:
        yield 'analyze_calls', dict(symbolFqn=name, analysisKind='OUTGOING_CALLS',
                                    depth=0, timeout=60000)


def cases(root):
    return lookup(root, PROBES)
