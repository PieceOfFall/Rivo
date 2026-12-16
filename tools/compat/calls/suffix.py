"""Qualified name fragments, class suffixes and inherited methods on Java 8."""
from pathlib import Path
from .constructor_origins import ask

FILE = Path("src/suffix/Tracker.java")
WORDS = [
    "label", "relabel", "reLabel", "relabelItem", "reLabelItem", "reLABEL",
    "reLABELItem", "makeLabel", "readlabel", "readLabel", "readerLabelForRow",
    "labelAt", "labels", "labEntryLabel", "markLabeL", "arrangeLABel",
    "loadById", "loadBoxIndex", "lab_id", "labRow", "listBid", "billID",
    "addId", "addID", "addIdentifier", "appid", "AppId", "appIdList",
    "addIdentity", "enumId", "getGUID", "hasId", "getid", "getidString",
    "location", "local", "glocal", "localValue", "LocaleEntry", "getlocale",
    "startIO", "fileIO", "fileIOError", "fileIo", "fileio", "fileioError",
    "trio", "bio", "IOMode", "cutIo", "IoStream", "getURLForRequest",
    "url", "URL", "URLString", "userUrl", "createUrl", "userUrlForRequest",
    "noclue", "opCClass", "openCartLater", "visitOuterClass", "autoClose",
    "getNoClientCode", "onClose", "loadClass", "getObjectClass", "setColor"
]
SOURCE = "package suffix;\nclass Tracker {\n" + "".join(
    f"    void {name}() {{}}\n" for name in WORDS
) + """}
class LocalDatabase {
    static class LocalDate {}
    static class DateTime {}
    static class LabelPrinter {}
    void relabel() {}
}
class BaseTracker { void resetLabel() {} }
class ChildTracker extends BaseTracker {
    @Override void resetLabel() {}
}
"""
PROBES = [
    "label", "Label", "LABEL", "lAbEl", "LAb", "La", "Lab", "lab", "LAB",
    "ID", "Id", "id", "iD", "Iden", "IO", "io", "iO", "Io", "IOE",
    "url", "Url", "URL", "URLS", "uR", "U", "LBI", "lBI", "lBi", "LBi",
    "ocal", "ocalE", "Locale", "ocalV", "calc", "oCL", "ocl", "OCL", "OCl",
    "oCl", "oC", "OC", "oc", "Cli", "class", "Class", "CLass", "CLASS",
    "getURLForRequest", "rL", "reL", "ReL", "la*", "*lab*", "*Label", "Lab*"
]


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for fragment in PROBES:
        yield ask("suffix.Tracker." + fragment)
    for prefix in ["suffix", "suffix.LocalDatabase", "suffix.BaseTracker", "suffix.ChildTracker"]:
        for fragment in ["Label", "label", "Date", "date", "resetLabel", "LBI"]:
            yield ask(prefix + "." + fragment)
    for query in ["java.lang.String.String", "java.lang.String", "java.lang.StringBuilder.String",
                  "java.lang.StringBuffer.String", "java.lang.AbstractStringBuilder.String",
                  "java.util.Date", "java.util.Formatter.Date", "java.util.Formatter.DateTime"]:
        yield ask(query)
