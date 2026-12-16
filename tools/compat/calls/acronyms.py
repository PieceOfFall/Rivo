"""Distinguish starts and skipped letters within runs of capital letters."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/initials/Dictionary.java")
NAMES = (
    "getDOMClass getDOMClient getDOMEClient getDOMClassSig PROCESS_LINE "
    "LOCAL_CLIENT_FAILED ON_CLIENT_LINE WOODSTOX_CANT_LOAD "
    "recordOrderClass getOCL getOClass getOClient getOMClient getO_CLIENT_LINE "
    "getObjectClass getNoClientCode getFont_NoClientCode makePOALocalClientFactory "
    "getOIDCode getOIDDress openCaseLater checkOrderLabel openCostLine openCLItem "
    "validateIORClass insertIONClient goCodeList getFooClient get_OxCodeLength "
    "orderClient launchCLIENT optionCLIToken optionCLIENT option_class_label "
    "reLABELItem getGUIDName getIDName getUIDName configureURLClass getUrlClass "
    "parseHTTPRecord enableXMLTag getXMLLabel getXMLabel getXXLabel getXLabel "
    "getXLabelItem getXHRLabel getXLABEL requestXYZ zipGZIPName copyZIPName "
    "setPOSTBody startOutputLayer newIOClientLine setABCThing process_B_C "
    "TEST_ABC_THING TEST_AB_THING TEST_B_THING addBeginCounter xABookCharge"
).split()
SOURCE = """package initials;
class Dictionary {
""" + ''.join('    void ' + name + '() {}\n' for name in NAMES) + """}
"""
PROBES = [
    "oCL", "OCL", "ocL", "oCl", "OCl", "OC", "Oc", "oC", "oc", "ocl",
    "oCLa", "OCLa", "oCLA", "oCC", "oCli", "oClie", "OClie", "oID", "oIC",
    "oL", "OL", "IO", "ioC", "iOC", "IOC", "IOCL", "iOCL", "IoCL", "dOC",
    "Id", "iD", "iDN", "IdN", "IDN", "idN", "uidN", "UIDN", "gN", "GN",
    "xi", "xL", "XL", "Xml", "XmL", "XML", "XMLL", "xMLL", "xML", "xmL",
    "LBI", "LAbI", "lBI", "LabI", "labI", "lI", "LB", "lb", "lB",
    "pB", "PB", "tR", "TR", "tpR", "TPR", "aT", "AT", "bT", "BT",
    "aBC", "abC", "aC", "AC", "ABC", "ABCt", "ABT", "aBT", "aBt", "bC",
    "pN", "PN", "ipN", "IPN", "uC", "UC", "rC", "RC",
]


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for fragment in PROBES:
        yield ask('initials.Dictionary.' + fragment)
