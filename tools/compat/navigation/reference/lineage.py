"""Java 8 reference search and call hierarchy are directional. Compare both sides."""

import json
import re

# Each child is a complete one-segment treePath, optionally followed by its usage count.
# A parent can be the root of a query even when it has no children.
PROBES = [
    ("out", "KeyCursor.KeyCursor()", "java.lang.Object() KeyCursor.init()"),
    (
        "in",
        "KeyCursor.KeyCursor()",
        (
            "GuidedCursor(boolean) GuidedCursor(int) IdleCursor() "
            "KeyCursor(String) Builders.lambda() Builders.normally()*2 Builders.references()"
        ),
    ),
    ("out", "KeyCursor.KeyCursor(java.lang.String)", "KeyCursor()"),
    (
        "in",
        "KeyCursor.KeyCursor(java.lang.String)",
        "GuidedCursor(String) Builders.active Builders.normally() Builders.references()",
    ),
    ("out", "IdleCursor", "KeyCursor()"),
    ("in", "IdleCursor", ""),
    ("out", "GuidedCursor.GuidedCursor(int)", "KeyCursor()"),
    ("in", "GuidedCursor.GuidedCursor(int)", "GuidedCursor()"),
    ("out", "GuidedCursor.GuidedCursor()", "GuidedCursor(int)"),
    ("out", "TokenBatch.TokenBatch", "java.lang.Object() TokenBatch.prepare()"),
    (
        "in",
        "TokenBatch.TokenBatch",
        "NoTokens() SomeTokens(String) SomeTokens(int) Builders.batches()*2 Builders.references()",
    ),
    ("out", "NoTokens", ""),
    ("in", "NoTokens", ""),
    ("out", "SomeTokens.SomeTokens(int)", ""),
    ("out", "GraphMode.GraphMode()", ""),
    ("in", "GraphMode.GraphMode()", "GraphMode"),
    ("out", "GraphMode.GraphMode(int)", ""),
    ("in", "GraphMode.GraphMode(int)", "GraphMode*2"),
    ("out", "Builders.references", "KeyCursor() KeyCursor(String) TokenBatch(String...)"),
    ("out", "Builders.anonymous", "KeyCursor() KeyCursor(String)"),
    ("out", "Builders.normally", "KeyCursor()*2 KeyCursor(String)"),
    ("out", "Builders.lambda", "KeyCursor()"),
    ("out", "Builders.batches", "TokenBatch(String...)*2"),
    (
        "out",
        "Wire.roundTrip",
        "WireA.roundTrip(String) WireB.roundTrip(String) WireSub.roundTrip(String)",
    ),
    (
        "in",
        "Wire.roundTrip",
        (
            "WireUsers.asA(WireA) WireUsers.asB(WireB) WireUsers.asBound(T) "
            "WireUsers.asSub(WireSub) WireUsers.asWire(Wire<String>) WireSub.roundTrip(String) "
            "WireUsers.useLambda() WireUsers.viaRef(WireA)"
        ),
    ),
    ("out", "WireA.roundTrip", "WireSub.roundTrip(String)"),
    (
        "in",
        "WireA.roundTrip",
        (
            "WireUsers.asA(WireA)*2 WireUsers.asBound(T)*2 WireUsers.asSub(WireSub)*2 "
            "WireUsers.asWire(Wire<String>) WireSub.roundTrip(String)*2 WireUsers.useLambda() WireUsers.viaRef(WireA)*2"
        ),
    ),
    ("out", "WireB.roundTrip", ""),
    (
        "in",
        "WireB.roundTrip",
        (
            "WireUsers.asB(WireB)*2 WireUsers.asBound(T) "
            "WireUsers.asWire(Wire<String>) WireUsers.useLambda()"
        ),
    ),
    ("out", "WireSub.roundTrip", "WireA.roundTrip(String)"),
    (
        "in",
        "WireSub.roundTrip",
        (
            "WireUsers.asA(WireA) WireUsers.asBound(T) WireUsers.asSub(WireSub)*2 "
            "WireUsers.asWire(Wire<String>) WireUsers.useLambda() WireUsers.viaRef(WireA)"
        ),
    ),
    ("out", "WireUsers.viaRef", "WireA.roundTrip(String)"),
    ("out", "WireUsers.useLambda", "Wire.roundTrip(K)"),
    ("out", "WireUsers.asBound", "WireA.roundTrip(String)"),
]


def label(direction, query):
    return f"{direction}-{query}"


def validate(expect, value):
    for direction, query, keys in PROBES:
        key = label(direction, query)
        rows = value(key).splitlines()
        expect(key, rows and "treePath=[]" in rows[0], "callable root")
        children = []
        for row in rows[1:]:
            segment = re.search(r"treePath=(\[.+\])\]$", row)
            count = re.search(r"\[(\d+) usages,", row)
            if not segment:
                expect(key, False, "non-truncated direct children")
                continue
            path = json.loads(segment[1])
            expect(key, len(path) == 1, "one child segment")
            child = path[-1].removeprefix("lineage.")
            children.append(child + ("*" + count[1] if count else ""))
        expect(key, children == keys.split(), f"{keys!r}, got {children}")
