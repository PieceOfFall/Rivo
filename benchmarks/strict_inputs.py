"""Generate a fixed Java request list from source alone, before either server runs."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import sys

import tree_sitter
import tree_sitter_java


TYPES = {
    "class_declaration", "interface_declaration", "enum_declaration", "record_declaration",
}


def position(path, data, node):
    row, byte_column = node.start_point
    prefix = data[node.start_byte - byte_column : node.start_byte].decode("utf-8")
    column = len(prefix.encode("utf-16-le")) // 2 + 1
    return dict(filePath=path, line=row + 1, column=column)


def declarations(root, paths):
    parser = tree_sitter.Parser(tree_sitter.Language(tree_sitter_java.language()))
    types, methods, calls = [], [], []
    for path in paths:
        data = (root / path).read_bytes()
        children = parser.parse(data).root_node.named_children
        package = next(
            (part.text.decode() for child in children if child.type == "package_declaration"
             for part in child.named_children if part.type in {"identifier", "scoped_identifier"}),
            None,
        )
        for declaration in children:
            if declaration.type not in TYPES:
                continue
            name = declaration.child_by_field_name("name")
            body = declaration.child_by_field_name("body")
            if not name or not body or name.text.decode() != Path(path).stem:
                continue
            types.append(position(path, data, name))
            owner = ".".join(filter(None, (package, name.text.decode())))
            members = [
                (member, member.child_by_field_name("name"))
                for member in body.named_children if member.type == "method_declaration"
            ]
            counts = Counter(key.text for _, key in members if key)
            for member, key in members:
                if not key:
                    continue
                methods.append(position(path, data, key))
                if counts[key.text] == 1 and member.child_by_field_name("body") is not None:
                    calls.append(f"{owner}.{key.text.decode()}")
        # Stop only at file boundaries. The cutoff is part of the sample definition.
        if len(calls) > 500 and len(methods) > 1000:
            break
    return types, methods, calls


def requests(root, seed, sources=("src",), counts=(120, 15, 45, 30)):
    def rank(item):
        return sha256(f"{seed}:{item}".encode()).digest()

    files, type_count, method_count, call_count = counts
    if min(counts) < 0 or not any(counts):
        raise ValueError("Expected non-negative sample counts and at least one request")
    root = root.resolve(strict=True)
    candidates = set()
    for source in sources:
        directory = (root / source).resolve(strict=True)
        if not directory.is_relative_to(root) or not directory.is_dir():
            raise ValueError(f"Invalid source root {source}")
        candidates.update(
            path.relative_to(root).as_posix() for path in directory.rglob("*.java")
            if path.stem not in {"module-info", "package-info"} and not path.is_symlink()
        )
    paths = sorted(candidates, key=rank)
    types, methods, calls = declarations(root, paths)
    available = tuple(map(len, (paths, types, methods, calls)))
    if any(wanted > found for wanted, found in zip(counts, available)):
        raise ValueError(f"Requested {counts}, only {available} candidates available")
    for path in paths[:files]:
        yield "get_file_problems", dict(filePath=path, errorsOnly=False, timeout=90000)
    methods.sort(key=lambda item: rank(json.dumps(item, sort_keys=True)))
    for location in types[:type_count] + methods[:method_count]:
        yield "get_symbol_info", location
    for i, name in enumerate(sorted(calls, key=rank)[:call_count]):
        yield "analyze_calls", dict(
            symbolFqn=name,
            analysisKind="OUTGOING_CALLS" if i % 2 else "INCOMING_CALLS",
            depth=1,
            maxChildren=20,
            timeout=90000,
        )


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("project", type=Path)
    cli.add_argument("--seed", default="rivo-v10")
    cli.add_argument("--source-root", action="append", help="Project-relative Java source root, repeatable")
    cli.add_argument("--counts", type=int, nargs=4, default=(120, 15, 45, 30),
                     metavar=("FILES", "TYPES", "METHODS", "CALLS"))
    args = cli.parse_args()
    data = list(requests(args.project, args.seed, args.source_root or ["src"], args.counts))
    sys.stdout.buffer.write(json.dumps(data, ensure_ascii=False, indent=1).encode("utf-8"))
