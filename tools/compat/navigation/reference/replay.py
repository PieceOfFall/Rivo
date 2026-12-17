"""Exact MCP replay of a verified live.py capture using the same generated project."""

import argparse
import json
import os
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from expectations import validate

sys.path.insert(0, str(Path(__file__).resolve().parents[4] / "benchmarks"))
from stdio import Server


def compare(server, report, project):
    differences = []
    actual = []
    for label, (name, params), reference in zip(
        report["labels"], report["requests"], report["results"], strict=True
    ):
        raw = server.call(
            "tools/call", {"name": name, "arguments": dict(params, projectPath=str(project))}
        )
        value = raw.get("structuredContent")
        if value is None:
            blocks = [item["text"] for item in raw["content"] if item["type"] == "text"]
            value = blocks[0] if len(blocks) == 1 else blocks
        response = {"error": bool(raw.get("isError")), "value": value}
        actual.append(response)
        if response != reference:
            differences.append(label)
    return {"labels": report["labels"], "results": actual, "differences": differences}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    parser.add_argument("--jdk8", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path, help="A new result file")
    args = parser.parse_args()
    project = (args.capture / "project").resolve(strict=True)
    report = json.loads((args.capture / "idea.json").read_text(encoding="utf-8"))
    validate(report)
    jdk = args.jdk8.resolve(strict=True)
    if f'JAVA_VERSION="{report["jdk"]}"' not in (jdk / "release").read_text().splitlines():
        parser.error("Use the same JDK as the reference run")
    output = args.output.resolve()
    if output.exists() or output.is_relative_to(project):
        parser.error("Use a new file outside the generated project")
    os.umask(0o077)
    os.environ["JAVA_HOME"] = os.environ["RIVO_JAVA_HOME"] = str(jdk)
    with (
        TemporaryDirectory(prefix="rivo-replay-") as cache,
        Server(args.binary.resolve(strict=True), project, cache, strict=True) as server,
    ):
        compared = compare(server, report, project)
    with output.open("x", encoding="utf-8") as stream:
        json.dump(compared, stream, ensure_ascii=False, indent=2)
        stream.write("\n")
    total, diffs = len(report["labels"]), compared["differences"]
    print(f"{total - len(diffs)}/{total} exact", " ".join(diffs))
    if diffs:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
