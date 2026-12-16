"""The MCP SDK filters the parent's environment. Pass only test toolchain paths."""
import os


def server_env():
    names = [
        "JAVA_HOME", "RIVO_JAVA_HOME", "RIVO_TOOLS_JAVA_HOME", "RIVO_KOTLIN_HOME",
        "RIVO_CACHE_DIR", "TMPDIR", "TEMP", "TMP",
    ]
    return {name: os.environ[name] for name in names if name in os.environ}
