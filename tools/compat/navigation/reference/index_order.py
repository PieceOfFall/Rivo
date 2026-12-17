"""Rebuild a Java 8 name index, reorder the input and distinguish warm and cold ties."""

import argparse
import asyncio
import json
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

import fixture
import verify
from launch import launch
from live import collect

GROUPS = {
    "astraSlate": 2,
    "brineDune": 5,
    "cobaltLeaf": 12,
    "daffodilJet": 17,
    "emberPlate": 21,
    "fjordRocket": 25,
    "galaxyShear": 41,
    "hazelWarp": 66,
}


def insert(slots, name):
    code = 0
    encoded = name.encode("utf-16le")
    for lo, hi in zip(encoded[::2], encoded[1::2], strict=True):
        unit = lo | (hi << 8)
        code = (code * 31 + unit) & 0xFFFFFFFF
    mixed = (code * 0x9E3779B9) & 0xFFFFFFFF
    index = (mixed ^ (mixed >> 16)) & (len(slots) - 1)
    while slots[index] is not None:
        index = (index + 1) % len(slots)
    slots[index] = name


def name_order(spellings):
    slots = [None] * 32
    for count, name in enumerate(spellings, 1):
        insert(slots, name)
        if count > 3 * len(slots) // 4:
            old, slots = slots, [None] * (2 * len(slots))
            for previous in reversed(old):
                if previous is not None:
                    insert(slots, previous)
    return list(filter(None, reversed(slots)))


def sources(project, phase):
    src = project / "src/atlas"
    src.mkdir(parents=True, exist_ok=True)
    layout = {}
    for number, (base, size) in enumerate(GROUPS.items()):
        ids = list(range(size))
        lines = ["package atlas;", f"class Group{number} {{"]
        if phase in ("reversed", "fresh"):
            ids.reverse()
        elif phase == "padded":
            ids = ids[1::2] + ids[::2][::-1]
            lines += [f"    void padding{number}No{i}() {{}}" for i in range(27)]
        layout[base] = {}
        for index in ids:
            method = "".join(
                c.upper() if index & (1 << bit) else c.lower() for bit, c in enumerate(base)
            )
            layout[base][len(lines) + 1] = method
            lines.append(f"    void {method}() {{}}")
        lines.append("}")
        (src / f"Group{number}.java").write_text("\n".join(lines) + "\n", encoding="utf-8")
    return layout


def capture(phase, idea, jdk, work, output):
    print(phase, flush=True)
    project = work / "project"
    if not project.exists():
        fixture.sdk(work / "config", jdk)
        module, _ = fixture.module(project)
        fixture.save(module, project / "sample.iml")
    layout = sources(project, phase)
    classes = work / "classes"
    classes.mkdir(exist_ok=True)
    subprocess.run(
        [
            jdk / "bin/javac",
            "-encoding",
            "UTF-8",
            "-d",
            classes,
            *sorted(project.glob("src/atlas/*.java")),
        ],
        check=True,
        timeout=60,
        env={"HOME": str(work), "LANG": "C.UTF-8"},
    )
    target = output / phase
    target.mkdir()
    report = {
        "build": verify.BUILD,
        "labels": [],
        "requests": [],
        "results": [],
        "offsets": [],
        "layout": layout,
    }
    probes = {name: ("search_symbol", {"q": name}) for name in GROUPS}
    path = target / "idea.json"
    with launch(idea, project, work, target, True, mode="keys") as (url, trace):
        asyncio.run(collect(url, project, trace, report, path, probes))
    path.write_text(json.dumps(report, indent=2) + "\n")
    data = trace.read_bytes()
    observations = {}
    for name, result, lo, hi in zip(
        report["labels"], report["results"], report["offsets"][:-1], report["offsets"][1:], strict=True
    ):
        if result["error"] or result["value"].keys() != {"items"}:
            raise ValueError(f"Incomplete search for {name} in {phase}")
        keys = [
            s.split("\t")[1] for s in data[lo:hi].decode().splitlines() if s.startswith("accepted\t")
        ]
        ranked = [layout[name][entry["startLine"]] for entry in result["value"]["items"]]
        if sorted(keys) != sorted(ranked) or len(keys) != GROUPS[name]:
            raise ValueError(f"Lost results for {name} in {phase}")
        if phase in ("initial", "fresh") and name_order(layout[name].values()) != keys:
            raise ValueError(f"Fresh key enumeration changed for {name}")
        observations[name] = (keys, ranked)
    return observations


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("idea", type=Path)
    parser.add_argument("--jdk8", type=Path, required=True)
    parser.add_argument("--javap", default="javap")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    idea, jdk = args.idea.resolve(strict=True), args.jdk8.resolve(strict=True)
    output = args.output.resolve()
    if any(output.is_relative_to(base) for base in (idea, jdk)) or set("\r\n").intersection(
        str(output)
    ):
        parser.error("Use a separate output directory")
    verify.check(idea, args.javap)
    os.umask(0o077)
    output.mkdir(parents=True, exist_ok=False)
    with TemporaryDirectory(dir=output) as work:
        original = capture("initial", idea, jdk, Path(work), output)
        for phase in ["reversed", "padded"]:
            if capture(phase, idea, jdk, Path(work), output) != original:
                raise ValueError(f"Warm key positions changed in {phase}")
    with TemporaryDirectory(dir=output) as work:
        rebuilt = capture("fresh", idea, jdk, Path(work), output)
    changes = [
        sum(a != b for name in GROUPS for a, b in zip(original[name][i], rebuilt[name][i], strict=True))
        for i in (0, 1)
    ]
    print(f"{sum(GROUPS.values())} names  {changes[0]} keys moved  {changes[1]} results moved")
    if changes != [93, 31]:
        raise ValueError("Recheck the tie order on this build")


if __name__ == "__main__":
    main()
