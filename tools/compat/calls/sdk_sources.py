"""Follow incoming SDK paths into tools present only in Temurin 8 src.zip."""
from .constructor_origins import ask
from .sdk_pages import FILE, SOURCE, extend

PATHS = {
    "java.lang.String.trim": [
        "com.sun.tools.sjavac.CompileJavaPackages.createCompileChunks(Map<String, Set<URI>>, Map<String, Set<String>>, int, int)",
        "com.sun.tools.example.debug.bdi.MethodBreakpointSpec.normalizeArgTypeName(String)",
        "com.sun.tools.example.debug.gui.CommandInterpreter.parseBreakpointSpec(String)",
    ],
    "java.lang.Integer.parseInt(String)": [
        "com.sun.tools.example.trace.Trace(String[])",
        "com.sun.jmx.snmp.IPAcl.Parser.TrapNum()",
        "com.sun.jmx.snmp.SnmpEngineId.createEngineId(String, String)",
        "com.sun.tools.example.debug.gui.CommandInterpreter.executeCommand(String)",
    ],
    "java.lang.String.substring(int)": [
        "com.sun.tools.sjavac.Source(Module, String, File, File)",
        "com.sun.tools.sjavac.Source(Package, String, long)",
        "com.sun.tools.sjavac.Util.cleanSubOptions(String, Set<String>, String)",
        "com.sun.tools.sjavac.Source.addFilesInDir(File, int, File, Set<String>, boolean, List<String>, List<String>, ...)",
        "com.sun.tools.example.debug.bdi.ExecutionManager.findClassesMatchingPattern(String)",
    ],
}


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for symbol, paths in PATHS.items():
        for path in paths:
            tool, query = ask(symbol, 1, "INCOMING_CALLS")
            yield tool, dict(query, treePath=[path])
    for root_name in [
        "com.sun.tools.sjavac.JavacState.compareWithMakefileList",
        "com.sun.tools.example.debug.gui.CommandInterpreter.executeCommand",
        "com.sun.tools.corba.se.logutil.Input.Input",
        "com.sun.tools.sjavac.server.JavacServer.fork",
    ]:
        yield ask(root_name, 1, "INCOMING_CALLS")
