"""Check the pinned IDEA artifacts and JVM instruction locations used for observation."""

import argparse
import json
import re
import subprocess
import zipfile
from collections import defaultdict
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory

from evidence import digest, owner, targets

HERE = Path(__file__).resolve().parent
BUILD = "IU-263.8311.190"
INVENTORY = "1b472603f4a8bdd824b8964f01d8989093e65c35c4b06045b888f2ad6e9a1448"


def pinned_archives():
    lines = (HERE / "archives.sha256").read_text(encoding="utf-8").splitlines()
    return {item: expected for expected, item in (line.split("  ", 1) for line in lines)}


def branches():
    rows = (HERE / "branches.tsv").read_text(encoding="utf-8").splitlines()
    result = {}
    for row in rows:
        name, method, locations = row.split("\t")
        if (name, method) in result:
            raise ValueError(f"Duplicate probe {name}.{method}")
        result[name, method] = {
            int(offset): opcode for offset, opcode in (pair.split("=") for pair in locations.split())
        }
    return result


def read_build(idea):
    path = idea / "build.txt"
    if not path.is_file():
        path = idea / "Resources/build.txt"
    return path.read_text(encoding="utf-8").strip()


def check_build(idea):
    version = read_build(idea)
    if version != BUILD:
        raise ValueError(f"Found {version}. The breakpoints require {BUILD}")


def class_inventory(idea, files, needed, manifest):
    check_build(idea)
    pins = pinned_archives()
    selected = targets()
    if pins.keys() != selected.keys():
        raise ValueError("Archive list does not agree with scope.txt")
    inventory = []
    classes = {}
    observed = {}
    for archive, expected in sorted(pins.items()):
        path = (idea / archive).resolve(strict=True)
        if not path.is_relative_to(idea) or digest(path) != expected:
            raise ValueError(f"Unexpected IDEA archive {archive}")
        wanted = selected[archive]
        hashes = {}
        with zipfile.ZipFile(path) as jar:
            for member in sorted(jar.namelist()):
                if not member.endswith(".class") or owner(member) not in wanted:
                    continue
                if member in hashes or jar.getinfo(member).file_size > 8 << 20:
                    raise ValueError(f"Unexpected class {member}")
                payload = jar.read(member)
                hashes[member] = sha256(payload).hexdigest()
                inventory.append(f"{archive}\t{member}\t{hashes[member]}\n")
                name = member[:-6].replace("/", ".")
                if name in needed:
                    if name in classes:
                        raise ValueError(f"Conflicting classes named {name}")
                    # Generated filenames avoid trusting ZIP entry names as paths.
                    classes[name] = files / f"owner{len(classes)}.class"
                    classes[name].write_bytes(payload)
        missing = {n + ".class" for n in wanted} - hashes.keys()
        if missing:
            raise ValueError(f"Missing top-level entries in {archive} {sorted(missing)}")
        observed[archive] = (expected, hashes)
    if sha256("".join(inventory).encode("utf-8")).hexdigest() != INVENTORY:
        raise ValueError("The selected class inventory changed")
    if manifest:
        source = json.loads(manifest.read_bytes())
        entries = source["archives"]
        actual = {entry["path"]: (entry["sha256"], entry["classes"]) for entry in entries}
        if source["build"] != BUILD or len(entries) != len(actual) or actual != observed:
            raise ValueError("REA inventory differs from the independently read JAR entries")
    print(f"{BUILD}  {len(pins)} archives  {len(inventory)} class files", flush=True)
    return classes


def methods(listing):
    result = defaultdict(list)
    current = None
    for line in listing.splitlines():
        if line.startswith("  ") and not line.startswith("   "):
            current = None
            if "(" not in line:
                continue
            name = line.partition("(")[0].split()[-1].rsplit(".", 1)[-1]
            current = {}
            result[name].append(current)
        elif current is not None and (match := re.match(r"^\s+(\d+):\s+([a-z][a-z_0-9]*)\b", line)):
            current[int(match[1])] = match[2]
    return result


def check(idea, javap, manifest=None):
    points = branches()
    needed = {name for name, method in points}
    with TemporaryDirectory(prefix="rivo-nav-") as tmp:
        classes = class_inventory(idea, Path(tmp), needed, manifest)
        if classes.keys() != needed:
            raise ValueError(f"Unresolved owners {sorted(needed - classes.keys())}")
        # Parse each owner separately to avoid conflating bridge methods across classes.
        for name, path in sorted(classes.items()):
            listing = subprocess.check_output(
                [javap, "-J-Duser.language=en", "-p", "-c", "-s", path], encoding="utf-8", timeout=30
            )
            table = methods(listing)
            for (cls, method), expected in points.items():
                if name != cls:
                    continue
                matches = [m for m in table[method] if expected.items() <= m.items()]
                if len(matches) != 1:
                    raise ValueError(f"Check {name}.{method} again, {len(matches)} matching overloads")
    print(
        f"{len(needed)} observed classes  {len(points)} methods  "
        f"{sum(map(len, points.values()))} instruction locations",
        flush=True,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("idea", type=Path)
    parser.add_argument("--javap", default="javap", help="JDK 25 javap executable")
    parser.add_argument("--manifest", type=Path, help="Optional manifest.json from evidence.py")
    args = parser.parse_args()
    check(args.idea.resolve(strict=True), args.javap, args.manifest)
