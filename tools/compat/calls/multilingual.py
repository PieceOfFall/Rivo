"""Non-ASCII declaration names and boundaries in a Java 8 source file."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/writing/Office.java")
SOURCE = Path(__file__).resolve().parents[3] / "tests/fixtures/navigation/ordering/Office.java"


def extend(root):
    path = root / FILE
    path.parent.mkdir(exist_ok=True)
    path.write_bytes(SOURCE.read_bytes())


def cases(root):
    assert (root / FILE).read_bytes() == SOURCE.read_bytes()
    for q in ("yh", "yhfw", "yhml", "zhgl", "rjkf", "xjyh", "dqy", "dqyh",
              "YH", "Yh", "YHF", "*yh", "getyh", "yhxx", "fW", "fw",
              "jkap", "wjlj", "clYW", "cxjz", "zxjz", "tz", "dd", "kx",
              "用户", "户", "服", "用户服", "用服", "户服", "用*务", "读取",
              "接口A名", "接口ab", "接口AB名", "API名", "API称", "api名", "用H求",
              "文路", "AB漢", "AB字", "ab字", "a字", "発", "カひ", "カD", "ひカ",
              "Δο", "δο", "Δ", "έλ", "Office.yh", "writing.Office.yh", "Office.用服",
              "yh.新建", "用户.新建", "用户.xjyh", "用户服务.更新账", "Office#读取"):
        yield "search_symbol", {"q": q, "paths": ["src/writing/"]}
        if q not in ("yh.新建", "用户.新建", "用户.xjyh", "用户服务.更新账", "Office#读取"):
            yield ask(q if "." in q else "writing.Office." + q)
