"""Reproduce IDEA method results without starting a service or loading a user project."""

import argparse
import hashlib
import subprocess
from pathlib import Path

import inputs
from native import adapter

BUILD = "IU-263.8311.190"
# The digest covers the echoed inputs, preserving empty strings and row order.
SUITES = {
    "signatures": (
        "Signatures",
        inputs.signatures,
        12,
        12300,
        "8c4b1e2d4dbbde52118412409b6427e35d02a2be4e6bdc07add79d3ae57b8902",
    ),
    "thresholds": (
        "NameMatches",
        inputs.thresholds,
        3,
        14526,
        "8946443e5ad37b4da85667d87205b7bccfdecca3611e0801ac52bb58e7506a40",
    ),
    "fallback": (
        "NameMatches",
        inputs.fallback,
        3,
        135,
        "acc767a603c753e0e5cc77cbdfc90a358496a1c059694d85dbee0f98970473fb",
    ),
    "patterns": (
        "Patterns",
        inputs.patterns,
        9,
        62720,
        "643bdd489cf7bfae7f32a94b529a6e4085ec15bbf0141bd0df7d04fb5095bd19",
    ),
}


def run_suite(command, output, name):
    adapter, cases, columns, total, expected = SUITES[name]
    requests = ["\t".join(row) for row in cases()]
    if len(requests) != total:
        raise ValueError(f"{name} generated {len(requests)} cases instead of {total}")
    result = subprocess.run(
        [*command, adapter],
        input="\n".join(requests) + "\n",
        stdout=subprocess.PIPE,
        encoding="utf-8",
        timeout=180,
        check=True,
    )
    digest = hashlib.sha256(result.stdout.encode("utf-8")).hexdigest()
    for number, (line, request) in enumerate(zip(result.stdout.splitlines(), requests, strict=True), 1):
        if len(line.split("\t")) != columns or not line.startswith(request + "\t"):
            raise ValueError(f"{name} row {number} has changed shape")
    (output / (name + ".tsv")).write_bytes(result.stdout.encode("utf-8"))
    print(f"{name:<12} {total:6d} {digest}", flush=True)
    return digest == expected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("idea", type=Path)
    parser.add_argument(
        "--output", required=True, type=Path, help="New local directory outside the IDE"
    )
    args = parser.parse_args()
    idea = args.idea.resolve(strict=True)
    output = args.output.resolve()
    if output.is_relative_to(idea):
        parser.error("Output must be outside the IDEA installation")
    build_path = idea / "build.txt"
    if not build_path.is_file():
        build_path = idea / "Resources/build.txt"
    build = build_path.read_text(encoding="utf-8").strip()
    print(f"IDEA {build}", flush=True)
    output.mkdir(parents=True, mode=0o700)
    command = [adapter(), idea]
    changed = [name for name in SUITES if not run_suite(command, output, name)]
    if changed or build != BUILD:
        raise SystemExit(f"Check the new results against {BUILD}. Changed suites {changed}")


if __name__ == "__main__":
    main()
