"""Deterministic inputs for the three local reference adapters."""

from itertools import product


def signatures():
    owners = [
        "",
        "a",
        "a.b",
        "java.lang.String",
        "司.表",
        "org.A$B",
        "a..b",
        ".a",
        "a#",
        "#",
        "p.P.Q.R",
    ]
    members = ["run", "R", "é", "加载", "go_42", "İ", "Inner", "A$B", "toString", ""]
    params = [
        "",
        "()",
        "(String)",
        "(int, int)",
        "(int,int)",
        "(java.lang.String)",
        "(List<A.B>, X...)",
        "(IntFunction<Foo>)",
        "(",
        "(()())",
        "())",
        " (long)",
        "#value",
        "((int) - (long))",
        "(String) extra",
    ]
    unique = {}
    for owner, sep, member, suffix, space in product(
        owners, [".", "#", "::", "$"], members, params, ["", " "]
    ):
        symbol = (owner + sep if owner else "") + member + suffix
        unique[space + symbol + space, member] = None
    yield from unique


def thresholds():
    for length in range(94, 104):
        base = "x" * length
        for begin, split, suffix in product(
            ["", "*", "**", " "], ["", "*", " ", "**"], ["B", "b", "Z", "K", "𐐨", "B* "]
        ):
            query = begin + base + split + suffix
            for candidate in [
                base + "B",
                base + "1B",
                base + "ab",
                base + "XYZ_B",
                "Start" + base + "B",
                base + " b",
                base + "*B",
                base + " Yb",
                base[:-1] + " B",
                base[:-1] + "*B",
                base + "K",
                base + "k",
                base + "K",
                base + "𐐀",
                base + "𐐨",
            ]:
                yield query, candidate
    for size, split, name in product(
        [98, 99, 100, 101, 102, 103, 200], ["*", " "], ["", "a", " ", "ab", "A", "*", "7", "名", "_"]
    ):
        yield split * size, name


def fallback():
    for pattern in ["*zh", "**zh", "*ZH", "zh", "*getKind", "*ыЕФКЕ", "*ыTАРТ", "*sTART", "*fcC"]:
        for name in [
            "账号",
            "is账号",
            "get账号",
            "set账号",
            "Get账号",
            "show账号",
            "纸盒",
            "zh账号",
            "getKind",
            "getKind",
            "ыефке",
            "start",
            "StartSample",
            "fetchCallCountEntry",
            "fetchCount",
        ]:
            yield pattern, name


def patterns():
    # Post-markup strings. Markup itself is tested with the actual MCP models.
    for model, owner, delimiter, member, suffix in product(
        ["class", "symbol"],
        ["", "A", "a.b", "司.表", "x.y.Z", "B$Inner", "𐐀"],
        [".", "#", "$", "..", ".#", "#.", "$.", "*", "", "::"],
        ["", "x", "abc", "字", "𐐨", "x.y", "c$K", "a#b"],
        ["", ".", "#", " ", "* ", "(int)", "()", "$1"],
    ):
        query = owner + delimiter + member + suffix
        for left in ["", "of ", "extra.", "X", "9", "$", "é"]:
            yield model, query, left + owner + "." + member
