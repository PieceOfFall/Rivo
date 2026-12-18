"""Extract a local inventory from an IDEA installation with REA. No downloads."""

import argparse
import json
import re
import subprocess
import zipfile
from collections import defaultdict
from hashlib import sha256
from pathlib import Path

HERE = Path(__file__).resolve().parent


def digest(path):
    h = sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def targets():
    result = defaultdict(set)
    jar = None
    for line in (HERE / "scope.txt").read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        if line.startswith(" "):
            package, *names = line.split()
            if not jar or not names:
                raise ValueError(line)
            result[jar].update(package + "/" + name for name in names)
        else:
            jar = line
    return result


def evidence(directory, command, key, *args):
    report = directory / (command + ".json")
    subprocess.run(
        ["rea", command, *args, "--detail", "summary", "--evidence_output", str(report), "--json"],
        stdout=subprocess.DEVNULL,
        timeout=300,
        check=True,
    )
    records = json.loads(report.read_bytes())["records"]
    entries = [r for r in records if key in r["normalized_result"]]
    if len(entries) != 1:
        raise RuntimeError(f"{command} returned {len(entries)} reports for {key}")
    return entries[0]


def owner(name):
    return name.removesuffix(".class").partition("$")[0]


def extract(idea, jar, wanted, directory):
    directory.mkdir()
    source = (idea / jar).resolve(strict=True)
    if not source.is_relative_to(idea):
        raise ValueError(f"Unexpected archive path for {jar}")
    inspected = evidence(directory, "inspect-artifact", "occurrences", str(source))
    digest_before = digest(source)
    if inspected["subject"]["identity"]["sha256"] != digest_before:
        raise RuntimeError(f"Inconsistent archive digest for {jar}")
    selected = {}
    ids = []
    for entry in inspected["normalized_result"]["occurrences"]:
        name = entry["logical_path"]
        if not name.endswith(".class") or owner(name) not in wanted:
            continue
        if not re.fullmatch(r"[\w$/]+\.class", name) or name in selected:
            raise ValueError(f"Unexpected or duplicate class entry {name}")
        if entry["entry_kind"] != "file" or entry["hash_status"] != "verified":
            raise RuntimeError(f"Unverified member {name}")
        selected[name] = entry
        ids.extend(["--occurrence-id", entry["occurrence_id"]])
    missing = wanted - {name.removesuffix(".class") for name in selected}
    if missing:
        raise RuntimeError(f"Missing top-level classes in {jar}: {sorted(missing)}")
    if not 0 < len(selected) <= 512:
        raise RuntimeError(f"Unexpected extraction size for {jar}")
    output = directory / "classes"
    extracted = evidence(
        directory, "extract-artifact", "artifacts", str(source), "--output-root", str(output), *ids
    )
    result = extracted["normalized_result"]
    artifacts = result["artifacts"]
    files = {a["relative_path"]: a for a in artifacts}
    if (
        not result["containment_verified"]
        or len(files) != len(artifacts)
        or files.keys() != selected.keys()
    ):
        raise RuntimeError(f"Invalid extraction for {jar}")
    classes = {}
    with zipfile.ZipFile(source) as z:
        expected = [s for s in z.namelist() if s.endswith(".class") and owner(s) in wanted]
        if sorted(expected) != sorted(selected):
            raise RuntimeError(f"Incomplete inventory for {jar}")
        for name, entry in sorted(files.items()):
            path = (output / name).resolve(strict=True)
            if (
                not path.is_relative_to(output)
                or path.stat().st_size > 8 << 20
                or entry["artifact_id"] != selected[name]["artifact_id"]
                or digest(path) != entry["sha256"]
                or path.read_bytes() != z.read(name)
            ):
                raise RuntimeError(f"Invalid class artifact {name}")
            classes[name] = entry["sha256"]
    if digest(source) != digest_before:
        raise RuntimeError(f"Archive changed during inspection of {jar}")
    print(f"{digest_before[:12]} {len(classes):3d} {jar}", flush=True)
    return {
        "path": jar,
        "sha256": digest_before,
        "inspect": inspected["evidence_id"],
        "extraction": extracted["evidence_id"],
        "classes": classes,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("idea", type=Path)
    parser.add_argument("--output", type=Path, required=True, help="A new local directory")
    args = parser.parse_args()
    idea = args.idea.resolve(strict=True)
    build_path = idea / "build.txt"
    if not build_path.is_file():
        build_path = idea / "Resources/build.txt"
    build = build_path.read_text(encoding="utf-8").strip()
    output = args.output.resolve()
    if output.is_relative_to(idea):
        parser.error("Output must be outside the IDEA installation")
    output.mkdir(mode=0o700, parents=True)
    version = subprocess.check_output(["rea", "--version"], text=True, timeout=20).strip()
    archives = [
        extract(idea, jar, names, output / f"{i:02d}")
        for i, (jar, names) in enumerate(targets().items())
    ]
    summary = {"build": build, "rea": version, "archives": archives}
    (output / "manifest.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    total = sum(len(jar["classes"]) for jar in archives)
    print(f"{build}  {len(archives)} archives  {total} verified classes")


if __name__ == "__main__":
    main()
