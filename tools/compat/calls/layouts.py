"""Navigation with Cyrillic names and standard desktop keyboard layouts."""
from pathlib import Path

from tempfile import TemporaryDirectory
from zipfile import ZipFile

from javac.fixture import attach
from .constructor_origins import ask

FILE = Path("src/writing/Layout.java")
SOURCE = Path(__file__).resolve().parents[3] / "tests/fixtures/navigation/ordering/Layout.java"


LIBRARY = """package ledger;
class Toolset {
    public void 用户详情记录() {}
    public void 处理订单请求() {}
    public void 检查当前账户() {}
    public void registerInvoice() {}
    public void findAvailableRoutes() {}
    public void Σύστημα() {}
    public void Straße() {}
    public void नमस्ते() {}
}
"""


def extend(root):
    path = root / FILE
    path.parent.mkdir(exist_ok=True)
    path.write_bytes(SOURCE.read_bytes())
    with TemporaryDirectory() as tmp:
        source = Path(tmp) / 'Toolset.java'
        source.write_text(LIBRARY, encoding='utf-8')
        attach(root, [source])


def cases(root):
    assert (root / FILE).read_bytes() == SOURCE.read_bytes()
    with ZipFile(root / "lib/annotated.jar") as jar:
        assert "ledger/Toolset.class" in jar.namelist()
    for q in (
        "а", "А", "ащ", "ащк", "ащкьфе", "ащкцфкв", "АЬ", "аштвФ", "АтвФ",
        "пуе", "ПУЕ", "пуеГыук", "пуеГыукИ", "пуеГыукФ", "пуеГыукФссщгте2", "пГФ",
        "зфкыуК", "ыЕФКЕ", "ыефке", "старт", "Привет", "пМ", "пО", "Счёт", "пуеU",
        "*пуе", "*пГФ", "дфнщге", "Layout.пуе", "дфнщге.пуе", "дфнщге#пуе",
        "дфнщге.Привет", "дфнщге.старт", "дфнщге.пМ",
    ):
        yield "search_symbol", {"q": q, "paths": ["src/writing/"]}
        if "." in q or "#" in q or len(q) > 4:
            yield ask(q)
    for q in (
        "y hxqjl", "yhxqjl", "clddqq", "jcdqzh", "检查当", "处订请", "*处理订", "订单请求",
        "用户详情", "купшыеукШтмщшсу", "аштвФмфшдфидуКщгеуы", "Σύστ", "ledger.Toolset.Straß",
        "ledger.Toolset.用户", "ledger.Toolset.yhxqjl", "ledger.Toolset.аштв", "Toolset.检查",
        "Toolset#registerIn", "Toolset#Σύ", "Toolset#नम",
    ):
        yield ask(q)
