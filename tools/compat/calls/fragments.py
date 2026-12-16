"""Disambiguate lowercase fragments, uppercase humps and type name lookup."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/words/Collect.java")
NAMES = (
    "octet2long octetLong octet_long octet2Long octet2LOUD openClose openCartLater "
    "parseObjectClass noClientCode getNoClient getNextObjectClass getOctetLength "
    "checkOriginClose dispatchOrderClass allocateClient onClose stopObjectClass "
    "recordClass onClock onClearMethod onCleanUp localValue localeValue glocal "
    "siit sit signalInvoiceTotal issueItemText simpleItemTask serverInputTest "
    "setInvoiceItemTotal serverIsInterrupted setInvoiceIdToken setInputToken "
    "setItemObjectToken requestIssueIdToken sipTest sitInTree seekInternetInterfaceType "
    "automaticLineButton authLineBar autoUploadLogBundle localizableFAULT_NOT_BOUND "
    "drawDefaultButton defaultBufferManagerRead drawDefaultButtonBorder faultBean "
    "getDefaultBinding getFaultBean getDefaultPrinterNameBSD createDefaultModelMBeanInfo "
    "userAgentLabel userID userId uid getGUID getID getGUIDName updateGuid putid "
    "newidname capitalID openXML getXMLTag childXml startHttp getHTTP buildhttp "
    "substring subString superstring makelabel relabel restorelabel hashlabel "
    "resetLabel createLabelName getlabel splitlabeltext relabelRows inputlabel"
).split()
SOURCE = """package words;
class Collect {
""" + ''.join('    void ' + name + '() {}\n' for name in NAMES) + """}
class Label {
    Label() {}
    void savelabel() {}
    void splitlabeltext() {}
    void getLabel() {}
}
class CodePoints { void label() {} }
class StringMap { void substring() {} }
"""
PROBES = [
    "oc", "ocl", "ocL", "oCl", "oCL", "OCL", "OC", "octL", "ol", "oL",
    "siIT", "SiIT", "siit", "siIt", "sIIT", "sIT", "sit", "sITe",
    "aulb", "auLB", "auLb", "AuLB", "AULB", "aULB", "aulB", "auL", "autL",
    "Id", "iD", "ID", "Guid", "GuID", "XML", "Xml", "HTTP", "Http",
    "String", "sTring", "StRing", "string", "Label", "label", "lbl", "lBl",
]


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for fragment in PROBES:
        yield ask('words.Collect.' + fragment)
    for query in ['words.Label', 'words.Label()', 'words.label', 'words.String', 'words.StringMap.String',
                  'words.StringMap.strin', 'words.Collect.substring', 'words.Collect.subString',
                  'java.lang.Strin', 'java.lang.string', 'java.lang.Stri', 'java.lang.String',
                  'java.lang.StrIng', 'java.util.Formatter.DateTime()', 'java.util.Formatter.DateTime.DateTime',
                  'java.util.Formatter.DateTime.DateTime()', 'java.util.DateTime',
                  'java.util.Formatter.DateTime(String)', 'java.util.Formatter.Flags']:
        yield ask(query)
