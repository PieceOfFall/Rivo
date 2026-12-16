"""Call target identity across nested classes and qualified overloads."""
from pathlib import Path

STORE = Path(__file__).resolve().parents[3] / 'tests/fixtures/jvm/Store.java'
FILES = {
    'dispatch/Store.java': STORE.read_text(encoding='utf-8'),
    'model/Dates.java': """package model;
import java.util.Date;
class Dates {
    String format(Date date) { return date.toString(); }
    String format(java.sql.Date day) { return day.toString(); }
    String format(Date date, String name) { return name; }
    void join(String... names) {}
    <T> void collect(java.util.List<T> values) {}
}
""",
    'east/Label.java': """package east;
public class Label {
    public String text() { return "East"; }
    public int weight(int i) { return 4; }
    public static class Style { public int count() { return 1; } }
}
""",
    'west/Label.java': """package west;
public class Label {
    public String text() { return "West"; }
    public String weight(String s) { return s; }
    public static class Style { public int count() { return 2; } }
}
""",
}

PROBES = """
dispatch.Store
dispatch.Store.Store
dispatch.Store.loadCart
dispatch.Store.loadCart(boolean)
dispatch.Store.LOADCART
dispatch.Sto.loadCart(int)
dispatch.loadCart
dispatch.Store.clo
dispatch.Store.Item.itemCode()
dispatch.RemoteStore.Item.itemCode()
dispatch.Store$Item.itemCode()
dispatch.Store#loadCart(String)
Store.loadCart(String)
loadCart(String)
loadCart(java.lang.String)
loadCart
LoadCart
loC
dispatch.Store.loadCart(int id)
dispatch.Store.loadCart(java.lang.String)
model.Dates.format
model.Dates.format(Date)
model.Dates.format(java.util.Date)
model.Dates.format(java.sql.Date)
model.Dates.format(java.util.Date, String)
model.Dates.format(java.util.Date, java.lang.String)
model.Dates.format(java.util.Date,java.lang.String)
model.Dates.format(Date, String)
model.Dates.format(Date,String)
model.Dates.join(String[])
model.Dates.join(String...)
model.Dates.collect(List<T>)
model.Dates.collect(java.util.List<T>)
east.Label.text
west.Label.text()
Label.text
Label#text()
east.Label.weight
west.Label.weight
east.Label.weight(String)
other.Label.weight(int)
other.Label.text()
east.Label.Style.count
west.Label.Style.count
east.Label$Style.count
Style.count()
east.Label
west.Label
java.util.List#add(E)
java.util.List.addAll(Collection<? extends E>)
java.util.Map.Entry.getKey()
java.util.Map.Entry.getValue()
java.util.ArrayList.add
java.util.ArrayList.add(E)
java.lang.String.substring( int )
java.lang.String.substring( int, int )
java.lang.String.indexOf(int, int)
java.lang.String.indexOf(java.lang.String, int)
java.lang.String.indexOf(String,int)
""".strip().splitlines()


def extend(root):
    for name, source in FILES.items():
        file = root / 'src' / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(source, encoding='utf-8')


def cases(root):
    for name, source in FILES.items():
        assert (root / 'src' / name).read_text(encoding='utf-8') == source
    for name in PROBES:
        yield 'analyze_calls', dict(symbolFqn=name, analysisKind='OUTGOING_CALLS',
                                    depth=0, timeout=60000)
    for direction in ('INCOMING_CALLS', 'OUTGOING_CALLS'):
        yield 'analyze_calls', dict(symbolFqn='dispatch.Store.clo', analysisKind=direction,
                                    depth=1, timeout=60000)
