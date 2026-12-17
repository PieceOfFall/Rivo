"""Stable invariants for the IDEA run. The full response is retained for exact replay."""

import json
import re
import sys
from collections import Counter
from pathlib import Path

import lineage
from cases import cases
from verify import BUILD

CLASS_ORDER = [
    "javafx.paint",
    "zipped.read",
    "data.binary",
    "app.local",
    "org.omega",
    "com.sun.example",
    "org.omg.demo",
    "sun.companion",
]
MEMBER_ORDER = [
    "com.sun.example",
    "javafx.paint",
    "zipped.read",
    "data.binary",
    "org.omg.demo",
    "sun.companion",
    "app.local",
    "org.omega",
]


def validate(report):
    probes = cases()
    if (
        report["build"] != BUILD
        or report["labels"] != list(probes)
        or report["requests"] != [[name, args] for name, args in probes.values()]
        or len(report["results"]) != len(probes)
    ):
        raise ValueError("Incomplete capture or different build/query set")
    origin = report["origin"]
    results = dict(zip(probes, report["results"], strict=True))
    errors, checked = [], set()

    def expect(key, condition, reason):
        checked.add(key)
        if not condition:
            errors.append(f"{key}  expected {reason}")

    def value(key, error=False):
        item = results[key]
        expect(key, item["error"] == error, f"error={error}")
        return item["value"]

    def search(key, count, more=False):
        response = value(key)
        if not isinstance(response, dict) or "items" not in response:
            errors.append(f"{key}  invalid search result")
            return []
        items = response["items"]
        expect(key, not response.get("partialResultReason"), "complete index and no timeout")
        expect(
            key,
            len(items) == count and response.get("more", False) is more,
            f"{count} positions and more={more}",
        )
        expect(key, len({tuple(sorted(m.items())) for m in items}) == len(items), "unique positions")
        return items

    def lines(key, wanted):
        got = [m.get("startLine") for m in search(key, len(wanted))]
        expect(key, got == wanted, f"lines {wanted}")

    def contains(key, *parts, error=False):
        text = value(key, error)
        expect(key, isinstance(text, str) and all(part in text for part in parts), str(parts))
        return text

    def alternatives(key, count):
        text = contains(key, "Ambiguous symbolFqn", error=True)
        names = re.findall(r"^  symbolFqn: (.+)$", str(text), re.MULTILINE)
        expect(key, len(names) == count, f"{count} alternatives")
        return names

    for key, message in {
        "blank": "Search query is empty",
        "negative": "limit must be > 0",
        "bad-exclude": "Exclude pattern is empty",
        "outside": "outside of the project",
        "type": "No callable symbol found",
        "type-args": "No callable symbol found",
        "empty": "symbolFqn must not be blank",
        "not-found": "No callable symbol found",
        "past": "treePath component not found",
        "depth": "depth must not be negative",
        "nodes": "maxNodes must be positive",
        "children": "maxChildren must be positive",
        "negative-offset": "childOffset must not be negative",
    }.items():
        contains(key, message, error=True)
    sdk = search("sdk", 5, True)
    expect(
        "sdk",
        any(m["filePath"].endswith(("/java/lang/Object.java", "/java/lang/Object.class")) for m in sdk),
        "JDK 8 on the search path",
    )
    anchor = search("limit-1", 1, True)
    for key in ["limit-2", "limit-5001", "scope", "basename", "directory", "spaced"]:
        expect(key, search(key, 1) == anchor, "same single location")
    for key in ["exclude", "exclude-project", "signature", "nested"]:
        search(key, 0)

    # The method and field have identical fully qualified names and scores. Their
    # contributors can finish in either order. Class-model results still come first.
    def grouped(key, classes, members):
        positions = [m.get("startLine") for m in search(key, len(classes) + len(members))]
        expect(
            key,
            positions[: len(classes)] == classes
            and sorted(positions[len(classes) :]) == sorted(members),
            f"{classes} then {members}",
        )

    for i, line in enumerate([3, 8, 14, 20, 26]):
        grouped(f"direct-{i}", [line], [line + 3, line + 2])
    for i, found in enumerate([[], [10], [17], [20]]):
        lines(f"collision-{i}", found)
    grouped("collision-4", [26], [29, 28])
    grouped("collision-all", [20, 26], [10, 17, 29, 28])
    grouped("collision-two", [3, 8, 14, 20, 26], [5, 6, 10, 11, 16, 17, 22, 23, 28, 29])
    for n in range(98, 102):
        exact = list(range(34 + (n - 98) * 6, 53, 6))
        lines(f"space-{n}", exact)
        search(f"star-{n}", 0)
        if n == 98:
            found = search("plain-98", 24)
            expect(
                "plain-98",
                sorted(m["startLine"] for m in found) == list(range(33, 57)),
                "both word starts and substrings",
            )
        else:
            lines(f"plain-{n}", exact)
    for key, order in [
        ("class", CLASS_ORDER),
        ("star-prefix", CLASS_ORDER),
        ("method", MEMBER_ORDER),
        ("field", MEMBER_ORDER),
    ]:
        paths = [m["filePath"] for m in search(key, 8)]
        got = [
            path.rsplit("/", 1)[0].split("!/")[-1].removeprefix("src/").replace("/", ".")
            for path in paths
        ]
        expect(key, got == order, f"package order {order}")
    search("members", 18)
    search("project", 2)
    for key in ["full", "only-project"]:
        expect(
            key,
            all(m["filePath"].startswith("src/app/") for m in search(key, 1)),
            "project method only",
        )

    source, mirror = origin == "project", origin == "mirror"
    attached = origin != "binary"
    lines("local", [13, 28] if source else [None])
    lines("visit", [4] if attached else [None])
    lines("inner", [34] if attached else [None])
    lines("outer", [12] if attached else [None])
    lines("start", [8] if source or mirror else [None])
    lines("enum", [43] if source else [None])
    # Same-name local declarations can tie. Exact order is still compared during replay.
    workers = [21, 29, 17, 46, 36] if source else [46, 36, None] if mirror else [None, None]
    positions = search("workers", len(workers))
    expect(
        "workers",
        Counter(m.get("startLine") for m in positions) == Counter(workers),
        f"deduplicated positions {workers}",
    )
    expect(
        "workers",
        {Path(m["filePath"]).name for m in positions if "startLine" not in m}
        == (
            set()
            if source
            else {"WidgetManager.class"}
            if mirror
            else {"WidgetManager.class", "ModeFlag.class"}
        ),
        "outer binary owners",
    )

    contains("suffix", "getMaximallySpecificSingleDynamicMethods(", "ext/nashorn.jar!")
    contains("ctor", "Single(String)", "Parent(String)")
    expect(
        "sub",
        alternatives("sub", 3) == ["link.Sub()", "link.Sub(String)", "link.Sub(int)"],
        "three constructors in order",
    )
    contains("sub-qualified", "Sub(String)", "Parent(String)")
    for key in ["sub-hash", "sub-default"]:
        contains(key, "└─ + Sub()", "link.Sub(String)")
    contains("sub-int", "Sub(int)", "Parent(int)")
    contains("implicit", "Child(int)", "Parent()")
    contains("process", "send(int, int, int, int, int, int, int, ...) [2 usages")
    contains("seven", "seven(String, int, int, int, int, int, int)", "flush()")
    contains("eight", "eight(String, int, int, int, int, int, int, ...)", "flush()")
    contains("nine", "nine(Map<String, Integer>, int, int, int, int, int, int, ...)", "flush()")
    for key in ["long", "overloads"]:
        expect(
            key,
            alternatives(key, 2) == ["arity.Endpoint.send(int, int, int, int, int, int, int, ...)"] * 2,
            "separate identities with equal display signatures",
        )
    for key in ["locals", "outer-tree", "worker-enum", "emitter"]:
        text = contains(
            key,
            {"outer-tree": "outerAnchor(int)", "worker-enum": "enumOnlyMarker()"}.get(
                key, "linkWorker()"
            ),
        )
        expect(key, ("\n" in text) == source, "only source PSI supplies outgoing bodies")
    names = alternatives("all-workers", 4)
    expect(
        "all-workers",
        set(names)
        == {
            "anonymous LocalContract.linkWorker()",
            "LumenWorker.linkWorker()",
            "nesting.ModeFlag.linkWorker()",
            "nesting.WidgetManager.Emitter.linkWorker()",
        },
        "worker owners",
    )
    contains("all-visits", "visitWidget(T)", "visitWidget(String)")
    contains("worker-body", "startWidget(int)")
    expect(
        "usage",
        ("\n" in contains("usage", "startWidget(int)")) == (source or mirror),
        "source references for the matching signature",
    )
    for key in ["short", "qualified", "hash", "package"]:
        packages = [s.removesuffix(".WeaveCandidate.weaveReceipt(int)") for s in alternatives(key, 8)]
        expected = MEMBER_ORDER if key == "short" else ["app.local", *MEMBER_ORDER[:6], "org.omega"]
        expect(key, packages == expected, f"package order {expected}")
    contains("fallback", "weaveReceipt(int)", "src/app/local/WeaveCandidate.java")
    contains("js", "└─ start ", "nashorn.jar!", "resources/fx/bootstrap.js")
    for key, child in [
        ("onlyNew", "constructed"),
        ("onlyCall", "requested"),
        ("both", "constructed"),
        ("reverse", "requested"),
        ("many", "requested"),
    ]:
        text = contains(key, "actions.Fetch()", f"actions.Fetch.{child}()")
        other = "constructed" if child == "requested" else "requested"
        expect(key, other not in text, "first descriptor retained")
        if key in ["both", "reverse", "many"]:
            contains(key, "3 usages" if key == "many" else "2 usages")
    contains("different", "stored()", "numbered()")
    contains("implicit-memo", "Memo() [2 usages", "Object()")
    contains("merge", "constructed()")
    contains("overload-usage", "run()")
    expect("root", "\n" not in contains("root", "└─ + build()"), "depth zero")
    contains("tree", "link.Child(int)", "link.Sub()", "link.Parent(String)", "java.lang.Object()")
    contains("paged", "link.Child(int)", "… and 1 more [treePath=[], childOffset=1]")
    expect("offset", "link.Child(int)" not in contains("offset", "link.Sub()"), "second page")
    contains("cut", 'treePath=["link.Child(int)"], childOffset=0', "treePath=[], childOffset=1")
    contains("branch", "link.Sub()", "Sub(String)", "Parent(String)")
    lineage.validate(expect, value)
    if checked != set(probes):
        errors.append(f"Unchecked probes {set(probes) - checked}")
    if errors:
        raise ValueError("\n".join(errors))
    print(f"{report['build']} JDK {report['jdk']} {origin}  {len(checked)} responses verified")


if __name__ == "__main__":
    validate(json.loads(Path(sys.argv[1]).read_text(encoding="utf-8")))
