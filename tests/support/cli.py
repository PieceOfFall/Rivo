"""CLI helpers with an explicit trust profile and bounded execution."""
import json
import subprocess


def _request(binary, root, profile, name, arguments, timeout):
    command = [binary, "--root", root, "--profile", profile, "--enhanced",
               "call", name, json.dumps(arguments)]
    response = subprocess.run(command, text=True, capture_output=True, timeout=timeout)
    if response.returncode:
        raise RuntimeError(f"{name} failed in {root}: {response.stderr}")
    return json.loads(response.stdout)


def read_only(binary, root, name, /, **arguments):
    return _request(binary, root, "read-only", name, arguments, 120)


def development(binary, root, name, arguments):
    return _request(binary, root, "development", name, arguments, 180)
