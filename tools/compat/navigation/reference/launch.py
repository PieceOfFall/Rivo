"""Launch a private IDEA MCP process. Never use the running user's IDE or SDK list."""

import os
import re
import signal
import socket
import subprocess
import time
from contextlib import contextmanager

from native import adapter


def wait_line(process, path, pattern, timeout):
    deadline = time.monotonic() + timeout
    while process.poll() is None and time.monotonic() < deadline:
        match = re.search(pattern, path.read_text(errors="replace"))
        if match:
            return match
        time.sleep(0.2)
    raise RuntimeError(f"Process not ready, see {path}")


@contextmanager
def process(args, env, cwd, log):
    with log.open("xb") as stream:
        proc = subprocess.Popen(
            args,
            cwd=cwd,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=stream,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        try:
            yield proc
        finally:
            if proc.poll() is None:
                try:
                    os.killpg(proc.pid, signal.SIGTERM)
                    proc.wait(timeout=25)
                except ProcessLookupError:
                    proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    os.killpg(proc.pid, signal.SIGKILL)
                    proc.wait(timeout=10)


@contextmanager
def observer(work, output, env, port, mode):
    trace = output / "events.tsv"
    stop = work / f"stop-{port}-{time.monotonic_ns()}"
    args = [adapter(), "observe", port, mode, stop]
    with process(args, env, work, trace) as client:
        wait_line(client, trace, r"(?m)^ready$", 30)
        yield trace
        if client.poll() is not None:
            raise RuntimeError(f"Observer stopped, see {trace}")
        # Let JDWP release any suspended thread and detach before terminating IDEA.
        stop.touch(exist_ok=False)
        if client.wait(timeout=10):
            raise RuntimeError(f"Observer failed, see {trace}")


@contextmanager
def launch(idea, project, work, output, trace, *, mode="navigation"):
    jbr = idea / "jbr/Contents/Home" if (idea / "jbr/Contents/Home").is_dir() else idea / "jbr"
    launcher = idea / "MacOS/idea" if (idea / "MacOS/idea").is_file() else idea / "bin/idea.sh"
    for directory in ["home", "system", "plugins", "tmp"]:
        (work / directory).mkdir(exist_ok=True)
    (work / "tmp").chmod(0o700)
    if trace:
        adapter()
    options = work / "idea.vmoptions"
    opts = [
        "-Xms256m",
        "-Xmx3000m",
        "-XX:ReservedCodeCacheSize=512m",
        "-XX:ActiveProcessorCount=4",
        "-Djava.awt.headless=true",
        "-Duser.language=en",
        "-Duser.country=US",
        "-Didea.is.internal=false",
        "-Didea.initially.ask.config=false",
        "-Didea.no.launcher=true",
        "-Didea.auto.reload.plugins=false",
        "-Didea.stats.enabled=false",
        f"-Duser.home={work}/home",
        f"-Didea.config.path={work}/config",
        f"-Didea.system.path={work}/system",
        f"-Didea.plugins.path={work}/plugins",
        f"-Didea.log.path={work}/logs",
        f"-Djava.io.tmpdir={work}/tmp",
    ]
    if trace:
        opts.append("-agentlib:jdwp=transport=dt_socket,server=y,suspend=n,address=127.0.0.1:0")
    options.write_text("\n".join(opts) + "\n")
    child = {
        "HOME": str(work / "home"),
        "JAVA_HOME": str(jbr),
        "LANG": "C.UTF-8",
        "PATH": f"{jbr}/bin:/usr/bin:/bin",
        "TMPDIR": str(work / "tmp"),
        "XDG_RUNTIME_DIR": str(work / "tmp"),
        "IDEA_VM_OPTIONS": str(options),
    }
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    args = [
        launcher,
        "mcpServer",
        f"--project={project}",
        f"--port={port}",
        "--allowed-tools=analyze_calls,analyzeCalls,searchSymbol,search_symbol",
        "--invocation-mode=direct",
    ]
    log = output / "idea.log"
    url = f"http://127.0.0.1:{port}/sse"
    with process(args, child, work, log) as server:
        wait_line(server, log, re.escape(url), 180)
        if trace:
            match = wait_line(server, log, r"Listening for transport dt_socket at address: (\d+)", 5)
            with observer(work, output, child, match[1], mode) as events:
                yield url, events
        else:
            yield url, None
