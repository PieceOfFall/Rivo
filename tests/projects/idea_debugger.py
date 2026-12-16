"""Real Kotlin/Java IDEA modules, JDWP and a JUnit-only test classpath."""
import argparse
import asyncio
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

from tests.support.client_env import server_env
from .idea_execution import fixture, iml, write
from tests.support.module_debug import debug_counter


MAIN = "app/src/app/Main.java"
SPEC = "app/spec/spec/MainTest.java"


def mixed(root, junit):
    fixture(root, 8)
    shutil.copyfile(junit, root / "app/standalone.jar")
    write(root / "app/app.iml", iml(8, """
      <orderEntry type="module" module-name="api"/>
      <orderEntry type="module-library" scope="TEST"><library name="JUnit">
        <CLASSES><root url="jar://$MODULE_DIR$/standalone.jar!/"/></CLASSES>
      </library></orderEntry>"""))
    write(root / "api/src/example/Bridge.kt", """package example
object Bridge {
    @JvmStatic fun value(): String = Api.id() + ":kt"
}
""")
    write(root / MAIN, """package app;
public class Main {
    public static String label(){return example.Bridge.value();}
    public static void main(String[] args){
        int counter = 8;
        boolean test = Main.class.getResource("/org/junit/jupiter/api/Test.class")!=null;
        System.out.println(counter+":"+System.getProperty("java.specification.version")+":"+label()+":"+test);
    }
}
""")
    write(root / SPEC, """package spec;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.assertEquals;
public class MainTest {
    @Test public void selected() {
        assertEquals("legacy:kt", app.Main.label());
    }
    @Test public void unrelated() {
        throw new AssertionError("must not run");
    }
}
""")
    write(root / "island/src/island/Hidden.java", "class Hidden { broken }")


async def verify(binary, tmp, junit):
    root = tmp / "mixed project"
    cache = tmp / "cache"
    mixed(root, junit)
    server = StdioServerParameters(
        command=str(binary),
        args=["--root", str(root), "--profile", "development", "mcp"],
        env={**server_env(), "RIVO_CACHE_DIR": str(cache)},
    )
    async with stdio_client(server) as streams, ClientSession(*streams) as client:
        await client.initialize()
        output = await debug_counter(client, MAIN, root / MAIN, 7)
        match = [s for s in output["output"].splitlines()
                 if s.startswith("9:") and s.endswith(":legacy:kt:false")]
        assert len(match) == 1, output
        print("IDEA JDWP", match[0], flush=True)
        before = {p.stem: p.stat().st_mtime_ns for p in cache.rglob("*.class")}
        assert set(before) == {"Main", "Bridge", "Api"}, before
        reply = await client.call_tool("execute_run_configuration",
                                       dict(filePath=SPEC, line=5, timeout=120000))
        assert not reply.isError, reply.content[0].text[:300]
        run = reply.structuredContent
        assert run["exitCode"] == 0 and "1 tests successful" in run["output"], run["output"][-1200:]
        print("strict JUnit selected method passed", flush=True)

    request = json.dumps(dict(symbolFqn="app.Main.label()", timeout=120000))
    command = [binary, "--root", root, "--profile", "development", "--enhanced",
               "call", "run_affected_tests", request]
    result = json.loads(subprocess.check_output(command, timeout=150,
                                                 env=dict(os.environ, RIVO_CACHE_DIR=str(cache))))
    assert result["status"] == "passed" and result["executed"] == 1, result
    assert result["cases"][0]["selector"] == "spec.MainTest#selected", result
    classes = list(cache.rglob("*.class"))
    assert {p.stem for p in classes} == {"Main", "Bridge", "Api", "MainTest", "TestOnly"}
    assert all(p.read_bytes()[6:8] == bytes([0, 52]) for p in classes)
    assert before == {p.stem: p.stat().st_mtime_ns for p in classes if p.stem in before}
    print("affected test passed, major 52, production outputs reused", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--junit", type=Path, required=True, help="JUnit console standalone 1.14.4")
    args = parser.parse_args()
    with TemporaryDirectory(prefix="idea-debug-") as directory:
        asyncio.run(asyncio.wait_for(verify(args.binary.resolve(strict=True), Path(directory), args.junit), 260))
