"""Assert stage boundaries without evaluating code or calling methods in the target JVM."""

import json
import sys
from collections import Counter
from pathlib import Path

from expectations import validate


def verify_events(report, trace):
    offsets = report["offsets"]
    events = trace.read_bytes()
    if (
        len(offsets) != len(report["labels"]) + 1
        or offsets != sorted(offsets)
        or offsets[-1] > len(events)
        or not report["trace"]
    ):
        raise ValueError("Incomplete event offsets")
    rows = [s.split("\t") for s in events.decode().splitlines()]
    counts = Counter(row[0] for row in rows)
    by_label = {}
    for label, start, end in zip(report["labels"], offsets[:-1], offsets[1:], strict=True):
        by_label[label] = [s.split("\t") for s in events[start:end].decode().splitlines()]

    def only(label, kind):
        return [row for row in by_label[label] if row[0] == kind]

    def require(check, label):
        if not check:
            raise ValueError(f"Unexpected observation at {label}")

    require(counts["installed"] == 10 and counts["ready"] == 1, "breakpoint installation")
    require(counts["compare"] and counts["contributor"], "proximity and contributor events")
    providers = {
        model: {row[3].partition("@")[0] for row in rows if row[0] == "contributor" and model in row[1]}
        for model in ("GotoClassModel2", "GotoSymbolModel2")
    }
    require(
        [len(names) for names in providers.values()] == [6, 28]
        and len(set.union(*providers.values())) == 32,
        "active contributor classes",
    )
    weights = [row[1].split(",") for row in rows if row[0] == "weighers"]
    require(
        len(weights) == 1 and len(weights[0]) == 15 and weights[0][9].endswith("SameModuleWeigher"),
        "null-context weigher order",
    )
    for key, models, size in [("limit-1", 1, 5), ("limit-2", 2, 10), ("limit-5001", 2, 5000)]:
        plans = only(key, "plan")
        require(len(plans) == models, key)
        for plan, model in zip(plans, ["GotoClassModel2", "GotoSymbolModel2"]):
            require(
                model in plan[1]
                and plan[2:7] == ["link.Single", "Single", "2147483647", str(size), "-"],
                key,
            )
        mapped = only(key, "map")
        require(
            mapped and all(row[3] == "1" and row[5] == str(models == 1).lower() for row in mapped),
            key + " navigation deduplication",
        )
    for key, expected in {
        "suffix": (0, 1, 1),
        "ctor": (0, 1, 1),
        "sub": (0, 3, 3),
        "sub-qualified": (1, 2, 1),
        "sub-hash": (0, 1, 1),
        "short": (8, 0, 8),
        "qualified": (8, 0, 8),
        "hash": (8, 0, 8),
        "fallback": (0, 1, 1),
        "locals": (1, 0, 1),
        "many": (1, 0, 1),
    }.items():
        selection = only(key, "selection")
        require(len(selection) == 1 and tuple(map(int, selection[0][2:])) == expected, key)
    for key in ["suffix", "sub", "fallback"]:
        sources = only(key, "source")
        require([row[1] for row in sources][:3] == ["226", "336", "491"], key + " source order")
        require([row[2] for row in sources][:3] == ["true", "true", "false"], key + " fallback")
        windows = only(key, "window")
        require(
            windows[0][3] == "500" and int(windows[0][2]) + int(windows[1][3]) == 500,
            key + " candidate budget",
        )
    for key, sequence in [("many", [("2", "2"), ("1", "3")]), ("both", [("1", "1"), ("1", "2")])]:
        usages = [
            (row[2], row[3])
            for row in only(key, "usage")
            if row[1] == row[4] == "actions.Fetch#Fetch()"
        ]
        require(usages == sequence, key + " caller/constructor identity")
    # The pair of local methods share one display identity. Follow the actual
    # first PSI object instead of pinning one JVM's hash-set iteration order.
    local = only("locals", "plain")
    require(
        len(local) == 2
        and local[0][1] != local[1][1]
        and all(row[2:] == ["false", "linkWorker", "LumenWorker.linkWorker()"] for row in local),
        "two distinct local method objects with a shared identity",
    )
    if report["origin"] == "project":
        positions = {row[1]: row[6] for row in only("workers", "map")}
        order = [positions.get(row[1]) for row in local]
        require(set(order) == {"17", "29"}, "map both PSI objects to source positions")
        text = report["results"][report["labels"].index("locals")]["value"]
        follow = {
            "17": "LumenWorker.visitWidget(String)",
            "29": "nesting.WidgetManager.startWidget(int)",
        }
        require(follow[order[0]] in text and follow[order[1]] not in text, "first identity wins")
    # A repeated reference is appended twice even though the UI counter stays at 1.
    refs = only("in-WireA.roundTrip", "reference")
    by_reference = {}
    for _, method, sought, owner, ref, count, before in refs:
        by_reference.setdefault((method, owner, ref), []).append((sought, count, before))
    repeated = [items for items in by_reference.values() if len(items) == 2]
    require(
        len(refs) == 12
        and len(repeated) == 5
        and all(a[0] != b[0] and a[1:] == ("1", "0") and b[1:] == ("1", "1") for a, b in repeated),
        "incoming method and deepest super references",
    )
    require(
        sum(row[2] == "2" for row in only("in-WireA.roundTrip", "usage")) == 5,
        "MCP reads actual reference list length",
    )
    require(
        {"27", "73", "78"} <= {row[1] for row in only("in-WireB.roundTrip", "related")},
        "receiver, type parameter and unrelated receiver paths",
    )
    for key in ["in-KeyCursor.KeyCursor()", "in-TokenBatch.TokenBatch"]:
        implicit = only(key, "implicit")
        require(len(implicit) == 2 and all(row[4] == "true" for row in implicit), key)
    print("Events verified", dict(counts))


if __name__ == "__main__":
    directory = Path(sys.argv[1])
    report = json.loads((directory / "idea.json").read_text(encoding="utf-8"))
    validate(report)
    verify_events(report, directory / "events.tsv")
