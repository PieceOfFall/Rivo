"""Order qualified method alternatives independently of overload resolution."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/sample/Gateway.java")
SOURCE = Path(__file__).resolve().parents[3] / "tests/fixtures/navigation/ordering/Gateway.java"


def extend(root):
    (root / FILE).write_bytes(SOURCE.read_bytes())


def cases(root):
    assert (root / FILE).read_bytes() == SOURCE.read_bytes()
    for term in (
        "hc hC HC HT htC HtC HTC http HTTP httpC HttpC HTTPC hCl HCl "
        "roB roBI rBI RBI rByI rouBI routeB RouteByID routBID "
        "uu UID uID Uid UUId uuid UUID UI UB UIB pUI PUI puI pUID "
        "id Id ID iD ide Ide Ident ByID "
        "val Val VAL vali valA valu Eval EvalE "
        "re Re res Res reset Reset REset reB rB RB resetB resetBody"
    ).split():
        yield ask("sample.Gateway." + term)
