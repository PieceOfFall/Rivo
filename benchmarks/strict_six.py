"""Verify all six frozen Java inputs, then replay them with strict MCP responses.

The argument contains six prepared project directories. With --prepare, write
the input lists to a new directory for use with the IDEA reference recorder.
"""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path

from strict_inputs import requests
from strict_replay import digest, replay


@dataclass(frozen=True)
class Case:
    name: str
    fingerprint: str
    roots: tuple = ("src",)
    counts: tuple = (120, 15, 45, 30)
    errors: tuple = ()


CASES = (
    Case("jackson", "06efeddf9d717907f8c6d1ac8e0f3b7a2b5c1ec717b5c0b1da00dbd59b038ca6"),
    Case("guava", "20155a42175b6556e0ebdf0e2b264a7c06bf878cc5583f2398fc358222d76b11"),
    Case("commons", "215521410ed1d65dfe7590aff367387a1089209eca93d6c17dc0e0dfdb0db492",
         errors=(183, 184, 187, 195)),
    Case("mybatis", "b3adf5197e7f0aafa3406aef439d9f12176b0737016dff290909b0172bef7456",
         roots=("src/main/java",), errors=(204,)),
    Case("ruoyi", "3dfa1f6664f46c784f49ca291249dbc82305f4b38011f96daf6ed4e543048acf",
         roots=tuple(f"ruoyi-{module}/src/main/java" for module in
                     ("admin", "common", "framework", "generator", "quartz", "system")),
         counts=(40, 8, 22, 15)),
    Case("petclinic", "dd92a52b67112148944338bcd04c243425b2f6fa0845d84eadf1d43127492e75",
         roots=("src/main/java", "src/test/java"), counts=(45, 6, 17, 9)),
)


def groups(folder, include_lint):
    for case in CASES:
        project = (folder / case.name).resolve(strict=True)
        batch = list(requests(project, "rivo-v10", case.roots, case.counts))
        if digest(batch) != case.fingerprint:
            raise ValueError(f"{case.name} request list changed ({digest(batch)})")
        yield case.name, "blind", project, batch, case.errors
        if include_lint:
            lint = [("lint_files", dict(files=[args["filePath"]], min_severity="warning",
                                        timeout=args["timeout"]))
                    for tool, args in batch if tool == "get_file_problems"]
            yield case.name, "lint", project, lint, ()


def run(args):
    # Check every input before timing the first project or writing any files.
    batches = list(groups(args.folder, args.include_lint))
    if args.prepare:
        args.prepare.mkdir()
    for name, group, project, batch, errors in batches:
        print(json.dumps(dict(project=name, group=group, count=len(batch),
                              requests=digest(batch), toolErrors=errors)), flush=True)
        if args.prepare:
            file = args.prepare / f"{name}-{group}.json"
            with file.open("x", encoding="utf-8") as out:
                json.dump(batch, out, indent=1, ensure_ascii=False)
        elif not args.check_only:
            replay(project, batch, candidate=args.bin, baseline=args.compare_bin,
                   rounds=args.rounds, expected_errors=errors)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", type=Path)
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--prepare", type=Path, metavar="NEW_DIR")
    mode.add_argument("--check-only", action="store_true")
    cli.add_argument("--bin", default="target/release/rivo")
    cli.add_argument("--compare-bin")
    cli.add_argument("--include-lint", action="store_true", help="Add 565 inspection-ID probes")
    cli.add_argument("--rounds", type=int, default=3)
    args = cli.parse_args()
    if args.rounds < 1:
        cli.error("Use at least one round")
    run(args)
