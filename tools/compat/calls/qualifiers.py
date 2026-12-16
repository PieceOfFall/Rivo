"""Short names, JVM member separators and overload qualification."""
from . import candidates

PROBES = """
Catalog.openCart(int)
Catalog.openCart(java.lang.String)
Catalog.openCart(String)
Catalog#openCart(int)
dispatch.Catalog#openCart(int)
dispatch.Catalog#openCart(java.lang.String)
dispatch.Catalog#openCart
dispatch.Catalog.Entry#getCode
dispatch.Catalog$Entry.getCode()
dispatch.Catalog$Entry#getCode()
wrong.Catalog.openCart
wrong.Catalog.openCart(int)
wrong.Catalog.openCart(java.lang.String)
Dispatch.Catalog.openCart(int)
dispatch.catalog.openCart(int)
DISPATCH.CATALOG.openCart(int)
dispatch.Catalog.OPENCart
dispatch.Catalog.openc
dispatch.Catalog.oC
dispatch.Catalog.Cart()
dispatch.Catalog.*Cart
dispatch.Catalog.close
dispatch.Catalog.CartLater
dispatch.Catalog.openCartLater
dispatch.Shop.checkout()
dispatch.Shop.checkout(dispatch.Catalog)
dispatch.Shop.checkout(Catalog c)
dispatch.Shop#checkout
dispatch.CatalogService
dispatch.CatalogService()
dispatch.RemoteCatalog
dispatch.RemoteCatalog.Entry.getCode()
dispatch.Catalog.Entry.getCode(int)
Entry.getCode
Entry.getCode()
Catalog.Entry.getCode()
getCode()
sample.Pipeline#clean
sample#Pipeline#clean(String)
sample#Pipeline#clean
sample.Pipeline.clean(java.lang.String)
sample.Pipeline#clean(String)
sample.Pipeline.clean(int n)
sample.Pipeline.Clean
sample.Pipeline#clean(int)
sample.Pipeline.clea
sample.Pipeline.CLEAN
sample.Pipeline.Clean(int)
Pipeline.clean
Pipeline.clean(int)
Pipeline.clean(java.lang.String)
java.util.List.add
java.util.List#add
java.util.List#add(E)
java.util.List#add(int,E)
java.util.List#add(int, E)
java.util.List.add(int,E)
java.util.List.add(int, E)
java.util.List.add(E)
java.awt.List.add
java.awt.List.add(String)
java.util.List.remove
java.util.List.remove(int)
java.util.Map$Entry.getKey()
java.util.Map$Entry#getKey()
java.util.Map.Entry#getKey()
Entry.getKey()
java.lang.String.tri
java.lang.String#substring(int, int)
java.lang.String#substring(int,int)
java.lang.String.substring(int,int)
java.lang.String.substring(int, int)
""".strip().splitlines()


def cases(root):
    return candidates.lookup(root, PROBES)
