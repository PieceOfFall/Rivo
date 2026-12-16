"""Audit complete depth-one SDK caller pages without weakening the raw comparison."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import re


END = re.compile(r'… no more children \[treePath=\[\], childOffset=(\d+), totalChildren=(\d+)]$')
MORE = re.compile(r'… and (\d+) more \[treePath=\[\], childOffset=(\d+)]$')
CHILD = re.compile(r'\[(?:(\d+) usages, )?filePath=("(?:[^"\\]|\\.)*"), treePath=(\[.*])]$')


def collect(requests, responses):
    pages = defaultdict(dict)
    for (name, args), reply in zip(requests, responses, strict=True):
        if (name != "analyze_calls" or args.get("analysisKind") != "INCOMING_CALLS"
                or args.get("depth") != 1 or args.get("treePath")):
            raise ValueError("Use a --call-sdk-pages replay")
        symbol = args["symbolFqn"]
        offset = args.get("childOffset", 0)
        if offset in pages[symbol] or reply.get("error", True):
            raise ValueError(f"{symbol} at {offset} failed or repeated")
        lines = reply["value"].splitlines()
        if not lines or not lines[0].endswith("treePath=[]]"):
            raise ValueError(f"{symbol} at {offset} has no root")
        end = END.search(lines[-1])
        if end:
            if len(lines) != 2 or offset != int(end[1]) or offset < int(end[2]):
                raise ValueError(f"Invalid empty page for {symbol} at {offset}")
            pages[symbol][offset] = (lines[0], None, int(end[2]))
            continue
        tail = MORE.search(lines[-1])
        if tail:
            lines.pop()
        rows = []
        for text in lines[1:]:
            hit = CHILD.search(text)
            if not hit:
                raise ValueError(f"Malformed caller in {symbol} at {offset}")
            count, file, path = hit.groups()
            signature, = json.loads(path)
            rows.append((signature, (int(count or 1), json.loads(file))))
        if len(rows) > args["maxChildren"]:
            raise ValueError(f"Page too long for {symbol} at {offset}")
        if tail and (not rows or int(tail[2]) != offset + len(rows)):
            raise ValueError(f"Invalid continuation for {symbol} at {offset}")
        pages[symbol][offset] = (lines[0], rows, int(tail[1]) if tail else 0)

    if not pages:
        raise ValueError("Missing caller pages")
    results = {}
    for symbol, series in pages.items():
        values = {}
        total = root = None
        for offset, (header, rows, remaining) in sorted(series.items()):
            if rows is None:
                if total != remaining or len(values) != total or root != header:
                    raise ValueError(f"Inconsistent end marker for {symbol} at {offset}")
                continue
            if root is None:
                root = header
                total = len(rows) + remaining
            if (offset != len(values) or header != root
                    or offset + len(rows) + remaining != total):
                raise ValueError(f"Inconsistent pagination for {symbol} at {offset}")
            for signature, entry in rows:
                if signature in values:
                    raise ValueError(f"Duplicate caller {signature} of {symbol}")
                values[signature] = entry
        if len(values) != total:
            raise ValueError(f"Missing final page of {symbol}")
        results[symbol] = values
    return results


def compare(folder):
    reference = json.loads((folder / "idea.json").read_text(encoding="utf-8"))
    observed = json.loads((folder / "rivo.json").read_text(encoding="utf-8"))
    left = collect(reference["requests"], reference["results"])
    right = collect(reference["requests"], observed)
    for symbol, expected in left.items():
        actual = right[symbol]
        common = expected.keys() & actual.keys()
        yield dict(symbol=symbol, idea=len(expected), rivo=len(actual), common=len(common),
                   missing=len(expected) - len(common), extra=len(actual) - len(common),
                   differentCounts=sum(expected[s][0] != actual[s][0] for s in common),
                   differentPaths=sum(expected[s][1] != actual[s][1] for s in common))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", type=Path, help="Output directory of compare.py --call-sdk-pages")
    values = list(compare(cli.parse_args().folder))
    for value in values:
        print(json.dumps(value, sort_keys=True))
    totals = {key: sum(v[key] for v in values) for key in values[0] if key != "symbol"}
    print(json.dumps(dict(total=totals), sort_keys=True))
