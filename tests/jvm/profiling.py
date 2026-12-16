"""Compare native JFR reports to the selected JDK's independent jfr tool."""
import argparse
from collections import Counter
from decimal import Decimal
import json
import os
from pathlib import Path
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import re

SOURCE = """package lab;
public class Busy {
    private static volatile Object sink;
    static long spin(long n) {
        for (int i = 0; i < 100000; i++) n = 31 * n + i;
        return n;
    }
    public static void main(String[] args) throws Exception {
        if ("check".equals(System.getProperty("flight.check"))) {
            java.util.List<String> vm = java.lang.management.ManagementFactory.getRuntimeMXBean().getInputArguments();
            if ("1.8".equals(System.getProperty("java.specification.version")) &&
                    !vm.contains("-XX:+DebugNonSafepoints")) System.exit(22);
            for (String option : java.lang.management.ManagementFactory.getRuntimeMXBean().getInputArguments()) {
                String prefix = "-XX:FlightRecorderOptions=repository=";
                if (option.startsWith(prefix)) {
                    java.nio.file.Path parent = java.nio.file.Paths.get(option.substring(prefix.length()));
                    if (java.nio.file.Files.getFileStore(parent).supportsFileAttributeView("posix")) {
                        for (java.nio.file.attribute.PosixFilePermission p : java.nio.file.Files.getPosixFilePermissions(parent)) {
                            if (!p.name().startsWith("OWNER_")) System.exit(21);
                        }
                    }
                }
            }
        }
        long until = System.nanoTime() + 2_000_000_000L;
        long n = 7;
        while (System.nanoTime() < until) {
            n = spin(n);
            sink = new byte[4096];
        }
        Object lock = new Object();
        synchronized (lock) { lock.wait(80L); }
        java.util.concurrent.locks.LockSupport.parkNanos(80_000_000L);
        System.gc();
        System.out.println("program output stays private " + n);
    }
}
"""

EVENTS = (
    "ExecutionSample", "NativeMethodSample", "ObjectAllocationInNewTLAB",
    "ObjectAllocationOutsideTLAB", "ObjectAllocationSample", "GarbageCollection",
    "CPULoad", "ThreadPark", "JavaMonitorEnter", "JavaMonitorWait",
)


def recording_settings(args, root, src):
    if not args.rotate:
        src.write_text(SOURCE)
        return "profile"
    profile = next(args.jdk.rglob("profile.jfc"))
    template = ET.parse(profile)
    write = template.find(".//event[@name='jdk.FileWrite']")
    assert write is not None
    for setting in write.iterfind("setting"):
        if setting.get("name") in ("threshold", "throttle"):
            setting.text = "off" if setting.get("name") == "throttle" else "0 ns"
            setting.attrib.pop("control", None)
    config = root / "rotate.jfc"
    template.write(config, encoding="utf-8")
    activity = """        try (java.io.FileOutputStream out = new java.io.FileOutputStream("private-rotation-file")) {
            for (int batch = 0; batch < 12; batch++) {
                for (int count = 0; count < 12000; count++) out.write(count);
                Thread.sleep(50);
            }
        }
"""
    src.write_text(SOURCE.replace("        long until", activity + "        long until"))
    return str(config)


def capture(args, root, src):
    settings = recording_settings(args, root, src)
    jdk = args.jdk / "bin"
    subprocess.run([jdk / "javac", "-g", src], cwd=root, timeout=60, check=True)
    output = root / "sample.jfr"
    cmd = [
        jdk / "java", "-Xmx96m", "-Dflight.secret=redact-flight-property",
        f"-XX:FlightRecorderOptions=repository={root},maxchunksize=1m",
        f"-XX:StartFlightRecording=settings={settings},dumponexit=true,filename={output}",
        "-cp", ".", "lab.Busy",
    ]
    subprocess.run(cmd, cwd=root, capture_output=True, check=True, timeout=60)
    return output


def reference(jdk, file):
    fields = ",".join(f"jdk.{name}" for name in EVENTS)
    raw = subprocess.check_output(
        [jdk / "bin/jfr", "print", "--json", "--stack-depth", "64", "--events", fields, file],
        timeout=60)
    events = {name: [] for name in EVENTS}
    for item in json.loads(raw)["recording"]["events"]:
        events[item["type"].removeprefix("jdk.")].append(item["values"])
    return events


def nanos(iso):
    return int(Decimal(iso.removeprefix("PT").removesuffix("S")) * 1_000_000_000)


def compare(report, events, n, chunks):
    counts = {kind: len(rows) * n for kind, rows in events.items()}
    assert report["recording"]["chunks"] == n * chunks
    cpu = report["cpu"]
    assert cpu["javaSamples"] == counts["ExecutionSample"]
    assert cpu["nativeSamples"] == counts["NativeMethodSample"]
    if cpu["javaSamples"] + cpu["nativeSamples"] < 10:
        assert any("samples" in msg for msg in report["warnings"])
    load = cpu["load"]
    assert load["count"] == counts["CPULoad"]
    for key in ("jvmUser", "jvmSystem", "machineTotal"):
        if load["count"]:
            mean = sum(v[key] for v in events["CPULoad"]) / len(events["CPULoad"])
            assert abs(mean - load[key]) < 1e-6, (mean, load)
    gc = report["gc"]
    assert gc["collections"] == counts["GarbageCollection"] > 0
    rows = events["GarbageCollection"]
    assert gc["pauseNanos"] == n * sum(nanos(e["sumOfPauses"]) for e in rows)
    assert gc["longestPauseNanos"] == max(nanos(e["longestPause"]) for e in rows)
    a = report["allocations"]
    for name, key, total, field in [
        ("ObjectAllocationSample", "samples", "weightedBytes", "weight"),
        ("ObjectAllocationInNewTLAB", "tlabRefills", "tlabBytes", "tlabSize"),
        ("ObjectAllocationOutsideTLAB", "outsideTlab", "outsideTlabBytes", "allocationSize"),
    ]:
        assert a[key] == counts[name]
        expected = sum(r[field] for r in events[name]) * n
        assert a[total] == expected, (total, a[total], expected)
    assert a["samples"] + a["tlabRefills"] > 0
    assert any(t["className"] == "byte[]" for t in a["byClass"])
    assert any(s.get("filePath") == "lab/Busy.java" and s["methodName"] == "main"
               for s in a["sites"]), a["sites"][:2]
    for event, key in [("ThreadPark", "park"), ("JavaMonitorEnter", "enter"), ("JavaMonitorWait", "wait")]:
        metric = report["contention"][key]
        assert metric["count"] == counts[event]
        assert metric["durationNanos"] == n * sum(nanos(e["duration"]) for e in events[event])
    calls = Counter()
    leaves = Counter()
    for event in events["ExecutionSample"] + events["NativeMethodSample"]:
        names = [f["method"]["name"] if f["method"]["type"]["name"] == "lab/Busy" else None
                 for f in (event.get("stackTrace") or {}).get("frames", [])]
        if names:
            leaves[names[0]] += n
            calls.update({name: n for name in set(names)})
    for name in ("spin", "main"):
        if calls[name]:
            match, = (s for s in cpu["hotspots"] if s["className"] == "lab.Busy"
                      and s["methodName"] == name)
            assert match["filePath"] == "lab/Busy.java" and match["line"] > 0
            assert match["totalSamples"] == calls[name] and match["selfSamples"] == leaves[name]
    print(n * chunks, "chunks", counts, flush=True)


def verify(args, root):
    src = root / "lab/Busy.java"
    src.parent.mkdir()
    file = capture(args, root, src)
    summary = subprocess.check_output([args.jdk / "bin/jfr", "summary", file], timeout=45, text=True)
    chunks = int(re.search(r"Chunks:\s+(\d+)", summary).group(1))
    if args.rotate:
        assert chunks >= 2, chunks
    events = reference(args.jdk, file)
    isolated = {key: os.environ[key] for key in ("TMPDIR", "TMP", "TEMP", "SystemRoot") if key in os.environ}
    isolated.update(PATH="", HOME=str(root), RIVO_CACHE_DIR=str(root.parent / "cache"))

    def call(name, request, *, trusted=False, failure=False):
        cmd = [args.binary.resolve(), "--root", root, "--enhanced"]
        env = isolated.copy()
        if trusted:
            cmd.extend(["--profile", "development"])
            env.update(PATH=str(args.jdk / "bin"), RIVO_JAVA_HOME=str(args.jdk), JAVA_HOME=str(args.jdk),
                       JAVA_TOOL_OPTIONS="-Dflight.check=check")
        result = subprocess.run([*cmd, "call", name, json.dumps(request)],
                                capture_output=True, env=env, text=True, timeout=90,
                                umask=0o022 if os.name == "posix" else -1)
        assert "redact-flight-property" not in result.stdout + result.stderr
        assert "private-rotation-file" not in result.stdout + result.stderr
        assert "program output stays private" not in result.stdout + result.stderr
        if failure:
            assert result.returncode, (name, result.stdout[:128])
            return
        assert result.returncode == 0, (name, result.stderr[:300])
        return json.loads(result.stdout)

    tool = "analyze_flight_recording"
    for n in (1, 2):
        sample = root / "multi.jfr"
        sample.write_bytes(file.read_bytes() * n)
        report = call(tool, {"filePath": sample.name, "limit": 50})
        compare(report, events, n, chunks)
    damaged = root / "damaged.jfr"
    for content in (b"", b"FLR\0", b"wrong" * 256, file.read_bytes()[:-50]):
        damaged.write_bytes(content)
        call(tool, {"filePath": damaged.name}, failure=True)
    call(tool, {"filePath": "../outside.jfr"}, failure=True)
    call(tool, {"filePath": file.name, "limit": 0}, failure=True)
    top = call(tool, {"filePath": file.name, "limit": 1, "projectOnly": True})
    for path in (top["cpu"]["hotspots"], top["allocations"]["sites"]):
        assert len(path) <= 1 and all(x["filePath"] == "lab/Busy.java" for x in path)
    cmd = {"filePath": "lab/Busy.java", "line": 8, "projectOnly": True}
    call("profile_run_configuration", cmd, failure=True)
    live = call("profile_run_configuration", cmd, trusted=True)
    assert live["exitCode"] == 0 and live["recording"]["chunks"] >= 1, live["exitCode"]
    assert any(s["filePath"] == "lab/Busy.java" for s in live["allocations"]["sites"])
    print("live CPU", live["cpu"]["javaSamples"], "samples", flush=True)
    assert not list((root.parent / "cache").rglob("*.jfr"))
    print("profile", args.jdk.name, "ok")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/rivo"))
    parser.add_argument("--jdk", type=Path, required=True)
    parser.add_argument("--rotate", action="store_true", help="Force real JVM chunk rotation")
    with tempfile.TemporaryDirectory(prefix="rivo-jfr-") as tmp:
        root = Path(tmp) / "app"
        root.mkdir()
        verify(parser.parse_args(), root)
