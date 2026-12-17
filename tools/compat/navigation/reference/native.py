"""Find the local Rust reference example. The binary is never packaged with Rivo."""

import json
import subprocess
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]


@cache
def adapter():
    result = subprocess.run(
        [
            "cargo",
            "build",
            "--release",
            "--locked",
            "--message-format=json-render-diagnostics",
            "-p",
            "rivo-jvm",
            "--example",
            "idea-reference",
        ],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        text=True,
        timeout=600,
        check=True,
    )
    for line in result.stdout.splitlines():
        record = json.loads(line)
        if (
            record.get("reason") == "compiler-artifact"
            and record["target"]["name"] == "idea-reference"
            and record.get("executable")
        ):
            return Path(record["executable"]).resolve(strict=True)
    raise RuntimeError("Cargo did not report the idea-reference executable")
