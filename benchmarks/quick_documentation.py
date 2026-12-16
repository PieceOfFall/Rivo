"""Validate and time Java 8 library or SDK documentation through MCP stdio on Linux."""
import argparse
import json
import os
import re
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import time
from zipfile import ZipFile

from roundtrip import estimate
from stdio import Server, elapsed

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools/compat"))
from navigation import library_docs, metadata_docs, sdk_docs
import sample


def valid(index, reply):
    if index == 4:
        return reply == {"documentation": ""}
    symbol = reply.get("symbolInfo", {})
    if symbol.get("declarationFile") != "lib/store.jar!/fixture/Store.class":
        return False
    if not symbol.get("declarationLine") or not reply.get("documentation"):
        return False
    expected = {19: 12, 20: 14, 21: 14, 25: 67, 32: 67, 33: 40, 34: 12, 37: 12}
    return index not in expected or symbol["declarationLine"] == expected[index]


def metadata_validator(index, reply):
    symbol = reply.get("symbolInfo", {})
    name = symbol.get("name", "")
    snippet = symbol.get("declarationText", "")
    doc = reply.get("documentation", "")
    if (symbol.get("declarationFile") not in {
            "lib/annotated.jar!/lib/Values.class", "lib/annotated.jar!/lib/Service.class"}
            or not symbol.get("declarationLine") or not name or name not in snippet or name not in doc):
        return False
    if index == 2:
        return '("start")' in doc and "@lib.Api" in snippet
    if name == 'hidden':
        return '@lib.Internal' in snippet and 'Internal' not in doc
    if name == 'many':
        return 'psi_element://java.lang.annotation.RetentionPolicy#RUNTIME' in doc
    if name == 'SYMBOL':
        return r'\u0000\uD83D\uDE00' in doc
    if name == 'nested':
        return '? extends java.lang.@lib.Check Number' in snippet
    if name == 'twice':
        return 'Contract(pure = true)' in doc
    return True


def sdk_validator():
    home = Path(os.environ.get("RIVO_JAVA_HOME") or os.environ["JAVA_HOME"])
    archive = home / "src.zip"
    if not archive.is_file():
        archive = home / "lib/src.zip"
    lines = {}

    def check(index, reply):
        documentation = reply.get("documentation", "")
        if index == 10:
            return reply == {"documentation": ""}
        if index in (22, 50):
            return "symbolInfo" not in reply and ("size =" if index == 22 else "trim =") in documentation
        symbol = reply.get("symbolInfo", {})
        name = symbol.get("name", "")
        line = symbol.get("declarationLine", 0)
        path, sep, entry = symbol.get("declarationFile", "").partition("!/")
        if (not sep or Path(path).is_absolute() or not path.endswith("/src.zip")
                or not entry.endswith(".java") or not line or not name):
            return False
        # Read only the configured SDK. No file path returned by the server
        # is used for filesystem access. Exclude validation from latency.
        if entry not in lines:
            with ZipFile(archive) as src:
                lines[entry] = src.read(entry).decode("utf-8").splitlines()
        _, token, *offset = sdk_docs.PROBES[index]
        requested = re.match(r"\w+", token[offset[0] if offset else 0:]).group()
        linked = ("psi_element://" in documentation if index != 53 else
                  documentation.startswith("[`java.util.Optional<@NotNull") and
                  all(text in documentation for text in ("@Nullable", "Params:", "Returns:")))
        return (requested == name and line <= len(lines[entry])
                and name in lines[entry][line - 1] and name in symbol.get("declarationText", "")
                and name in documentation and linked)

    return check


def run(args, base):
    root = base / "fixture"
    sample.create(root)
    fixture = sdk_docs if args.sdk else library_docs
    validate = sdk_validator() if args.sdk else valid
    if args.metadata:
        fixture, validate = metadata_docs, metadata_validator
    fixture.extend(root)
    probes = list(fixture.cases(root))
    if args.no_sdk:
        # Build the fixture first. Do not make a JDK available to the server.
        for key in ("RIVO_JAVA_HOME", "RIVO_TOOLS_JAVA_HOME", "RIVO_VINEFLOWER_JAR"):
            os.environ[key] = str(base / "missing")
    with Server(args.bin, root, base / "cache", strict=True) as server:
        def measure(n):
            tool, params = probes[n]
            begin = time.perf_counter()
            reply = server.tool(tool, **params)
            ms = elapsed(begin)
            return ms, validate(n, reply)

        cold, first = measure(0)
        readings = [measure(i) for _ in range(args.rounds) for i in range(len(probes))]
        metrics = estimate([ms for ms, _ in readings])
        valid_samples = sum(ok for _, ok in readings)
        print(json.dumps(dict(firstMs=round(cold, 3), firstValid=first, rss=server.rss(),
                              rotating=metrics, valid=valid_samples, samples=len(readings))), flush=True)
        if not first or valid_samples != len(readings):
            raise SystemExit("Some declarations were missing or incorrectly located")
        if args.max_p95_ms and metrics["p95"] > args.max_p95_ms:
            raise SystemExit("Library documentation exceeded the requested P95")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--max-p95-ms", type=float)
    variants = parser.add_mutually_exclusive_group()
    variants.add_argument("--metadata", action="store_true", help="Query annotated Java 8 class files")
    variants.add_argument("--no-sdk", action="store_true")
    variants.add_argument("--sdk", action="store_true", help="Resolve JDK declarations against src.zip")
    options = parser.parse_args()
    if options.rounds < 1:
        parser.error("--rounds must be positive")
    with TemporaryDirectory(prefix="rivo-bench-docs-") as tmp:
        run(options, Path(tmp))
