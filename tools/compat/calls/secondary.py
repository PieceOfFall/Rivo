"""Java 8 SDK package-private types sharing a source file with a public type."""
from .constructor_origins import ask
from .sdk_pages import FILE, SOURCE, extend

ROOTS = [
    "java.util.TaskQueue.add(TimerTask)",
    "java.util.TaskQueue.fixUp(int)",
    "java.util.TaskQueue.fixDown(int)",
    "java.util.TaskQueue.removeMin()",
    "java.util.TimerThread.mainLoop()",
    "java.util.TimerThread.run()",
    "java.util.SubList.get(int)",
    "java.util.SubList.add(int, E)",
    "java.util.SubList.size()",
    "java.lang.SystemClassLoaderAction.run()",
    "java.io.FilePermissionCollection.add(Permission)",
    "java.util.PropertyPermissionCollection.add(Permission)",
    "sun.security.pkcs11.ConstructKeys.constructPrivateKey(byte[], String)",
    "sun.security.pkcs11.ConstructKeys.constructPublicKey(byte[], String)",
    "sun.security.pkcs11.NativeKeyHolder.releaseKeyID()",
]


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for name in ROOTS:
        yield ask(name)
        yield ask(name, 1)
        yield ask(name, 1, "INCOMING_CALLS")
    for name in [
        "java.util.TaskQueue.fix", "java.util.TaskQueue.get", "java.util.SubList.add",
        "java.util.SubList.remove", "java.util.TimerThread.run", "java.util.TaskQueue",
        "java.io.FilePermissionCollection", "sun.security.pkcs11.ConstructKeys.construct",
        "sun.security.pkcs11.ConstructKeys.constructPrivate",
    ]:
        yield ask(name)
