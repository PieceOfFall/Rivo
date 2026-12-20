"""Compare two Linux release builds on isolated, read-only Java inspection workloads."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from strict_replay import digest, replay

HEX = "NegativeIntConstantInLongContext"
BITS = "PointlessBitwiseExpression"
CASES = ("sparse", "dense", "arithmetic", "bitwise")


def project(root, case, files, length):
    src = root / "src" / "bench"
    src.mkdir(parents=True)
    idea = root / ".idea"
    idea.mkdir()
    (idea / "misc.xml").write_text(
        '<project><component name="ProjectRootManager" languageLevel="JDK_1_8" '
        'project-jdk-name="temurin8" project-jdk-type="JavaSDK"/></project>',
        encoding="utf-8")
    (src / "Flags.java").write_text(
        "package bench; public interface Flags { int MASK = 0xffffffff; }\n", encoding="utf-8")
    if case == "dense":
        # Give each unrelated field a real posting, outside the inspected files.
        for batch in range(64):
            rows = [f"package bench; interface Extra{batch} {{"]
            for i in range(64):
                name = f"FLAG_{batch}_{i}"
                rows.append(f"    int {name} = 0xffffffff, COPY_{batch}_{i} = {name};")
            (src / f"Extra{batch}.java").write_text(
                "\n".join(rows + ["}", ""]), encoding="utf-8")

    expected = [(HEX, 3, 34, "WARNING")]
    if case == "bitwise":
        expected.append((BITS, 5, 38, "WARNING"))
    requests = []
    for i in range(files):
        name = f"Reader{i}"
        rows = ["package bench;", f"public class {name} {{",
                "    public long field() { return Flags.MASK; }",
                "    public long shadow(int MASK) { return MASK; }"]
        if case in ("arithmetic", "bitwise"):
            chain = (" + 1" if case == "arithmetic" else " | 0") * length
            rows.append("    public int chain(int x) { return x" + chain + "; }")
        path = src / f"{name}.java"
        path.write_text("\n".join(rows + ["}", ""]), encoding="utf-8")
        requests.append(["lint_files", dict(files=[path.relative_to(root).as_posix()],
                                            min_severity="warning", timeout=90000)])
    return requests, expected


def verify(path, expected, body):
    items = body.get("items", [])
    if len(items) != 1 or items[0].get("filePath") != path:
        raise RuntimeError(f"Missing or unexpected file in response for {path}")
    rows = items[0]["problems"]
    if any(row["severity"] == "ERROR" for row in rows):
        raise RuntimeError(f"Unexpected Java error in {path}")
    actual = [(row["inspectionId"], row["line"], row["column"], row["severity"])
              for row in rows if row.get("inspectionId") in (HEX, BITS)]
    if actual != expected:
        raise RuntimeError(f"Unexpected numeric diagnostics for {path}: {actual!r}")


def run(args):
    with TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        requests, expected = project(root, args.case, args.files, args.length)
        sources = [(p.relative_to(root).as_posix(), p.read_text(encoding="utf-8"))
                   for p in sorted(root.rglob("*")) if p.is_file()]
        print(json.dumps(dict(case=args.case, sources=digest(sources), files=len(requests),
                              expected=expected)), flush=True)

        def validate(i, body):
            verify(requests[i][1]["files"][0], expected, body)

        replay(root, requests, candidate=args.bin, baseline=args.compare_bin,
               rounds=args.rounds, validate=validate)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("case", choices=CASES)
    cli.add_argument("--bin", default="target/release/rivo")
    cli.add_argument("--compare-bin", required=True)
    cli.add_argument("--rounds", type=int, default=3)
    cli.add_argument("--files", type=int, default=32)
    cli.add_argument("--length", type=int, default=256, help="Operators per chain")
    args = cli.parse_args()
    if not 1 <= args.rounds <= 100 or not 1 <= args.files <= 256 or not 1 <= args.length <= 512:
        cli.error("Use 1..100 rounds, 1..256 files and 1..512 operators")
    run(args)
