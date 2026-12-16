#!/usr/bin/env python3
"""Install or verify optional JVM helpers. Run explicitly outside Rivo."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
TOOLS = json.loads((ROOT / "crates/toolchain/artifacts.json").read_text())
CENTRAL = "https://repo.maven.apache.org/maven2/"
LIMIT = 128 * 1024 * 1024


def local_dir():
    home = Path.home()
    if sys.platform == "darwin":
        base = home / "Library/Application Support"
    elif os.name == "nt":
        base = Path(os.environ["LOCALAPPDATA"])
    else:
        base = Path(os.environ.get("XDG_DATA_HOME") or home / ".local/share")
    return base / "rivo/toolchains"


def matches(path, digest):
    return (
        path.is_file()
        and path.stat().st_size <= LIMIT
        and hashlib.sha256(path.read_bytes()).hexdigest() == digest
    )


def ensure_jar(key, check):
    spec = TOOLS[key]
    directory = local_dir()
    destination = directory / Path(spec["artifact"]).name
    if not matches(destination, spec["sha256"]):
        if check:
            raise SystemExit(f"Missing or unexpected {key} artifact at {destination}")
        directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=directory) as temporary:
            staged = Path(temporary) / destination.name
            with urllib.request.urlopen(CENTRAL + spec["artifact"], timeout=90) as response:
                if not response.url.startswith("https://"):
                    raise SystemExit("Refusing a non-HTTPS download")
                data = response.read(LIMIT + 1)
            if hashlib.sha256(data).hexdigest() != spec["sha256"] or len(data) > LIMIT:
                raise SystemExit(f"Checksum or size mismatch for {key}")
            staged.write_bytes(data)
            staged.replace(destination)
    print(f"verified {key}  {destination}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify locally without downloading")
    parser.add_argument("names", nargs="*", help=", ".join(TOOLS))
    args = parser.parse_args()
    for key in args.names or TOOLS:
        if key not in TOOLS:
            parser.error(f"unknown artifact {key}")
        ensure_jar(key, args.check)


if __name__ == "__main__":
    main()
