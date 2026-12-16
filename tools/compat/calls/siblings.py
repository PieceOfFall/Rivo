"""Inherited declarations seen through different branches of the same base."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/sample/Branches.java")
SOURCE = Path(__file__).resolve().parents[3] / "tests/fixtures/navigation/siblings/Branches.java"


def extend(root):
    (root / FILE).write_bytes(SOURCE.read_bytes())


def cases(root):
    assert (root / FILE).read_bytes() == SOURCE.read_bytes()
    for owner in ["Target", "Branches", "First", "Unrelated"]:
        for depth in [1, 2]:
            yield ask(f"sample.{owner}.act", depth, "INCOMING_CALLS")
    for caller in ["implicit", "explicit", "peer", "parent", "mixed", "call"]:
        yield ask(f"sample.Second.{caller}", 2)
