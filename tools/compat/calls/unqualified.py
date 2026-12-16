"""Compare unqualified acronyms with owner-qualified and library searches."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/words/Dispatch.java")
NAMES = (
    "rivetVoice ribVoice receiveVoice readInvoice rigidVehicle "
    "rivetVisualEntry runInstanceVisitor receiveInputValue renderItemVoice "
    "rivet2Voice rivet_Voice makeRivetVoice arriveVoice queryRivet2Voice "
    "xRivetVisualEntry queryRIVoice rivetVOICE readIValue "
    "planQuickEntry planQueryEngine planQualityCheck plan_query_entry "
    "planQuotaExit parseLifecycleQueryEvent planQueue createPlanQueryEngine "
    "applyPlanQueue supplyQuantityEstimate plan2Queue planetQEntry"
).split()
SOURCE = "package words;\nclass Dispatch {\n" + "".join(
    f"    void {name}() {{}}\n" for name in NAMES
) + "}\n"
FRAGMENTS = (
    "rivo Rivo riVo RiVo RIVo rivoice Rivoice riVoice RiVoice rivOice "
    "rive rivee RivE riVE rv rV RV riv rivv RiVV rIVE "
    "planq Planq planQ planqe Planqe planQE plQu plqu plque "
    "Plque pqe PQE plQE plqE plqen plqeng planqeng PlanQEng"
).split()


def extend(root):
    (root / FILE).parent.mkdir(exist_ok=True)
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for fragment in FRAGMENTS:
        yield ask(fragment)
        yield ask("words.Dispatch." + fragment)
    for simple in [
        "Invoice", "invoice", "inVoice", "invOice", "initVoi",
        "Notice", "notice", "noticE", "notiCe", "NotiCE",
    ]:
        yield ask(simple)
