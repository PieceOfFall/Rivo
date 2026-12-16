"""Generate the offline JDK annotation index from verified public XML inputs."""
import argparse
from hashlib import sha1
from pathlib import Path
import re
from xml.etree import ElementTree
from zipfile import ZipFile

MANIFEST = Path(__file__).resolve().parents[2] / "crates/java-se/data/annotations/source-blobs.txt"


def erase(ty):
    depth = 0
    chars = []
    for ch in ty:
        if ch == "<":
            depth += 1
        elif ch == ">":
            depth -= 1
        elif not depth and not ch.isspace():
            chars.append(ch)
        assert depth >= 0, ty
    assert not depth, ty
    return "".join(chars).replace("...", "[]")


def location(text):
    owner, _, tail = text.partition(" ")
    if "(" not in tail:
        return owner + ("#" + tail if tail else ""), "-"
    signature, _, rest = tail.partition("(")
    inputs, _, slot = rest.partition(")")
    assert slot == "" or slot.strip().isdigit() or re.fullmatch(r"<\w+>", slot.strip()), text
    name = signature.rsplit(" ", 1)[-1] if " " in signature else "<init>"
    return f"{owner}#{name}({erase(inputs)})", slot.strip() or "-"


def extract(blob):
    # Legacy Java time metadata can contain a literal '<' in the item's name.
    xml = re.sub(rb"(<item name=')([^']*)(')",
                 lambda m: m[1] + m[2].replace(b"<", b"&lt;") + m[3], blob)
    for entry in ElementTree.fromstring(xml).findall("item"):
        for tag in entry.findall("annotation"):
            prefix = "org.jetbrains.annotations."
            name = tag.attrib["name"]
            if not name.startswith(prefix):
                continue
            row = [*location(entry.attrib["name"]), name[len(prefix):]]
            for value in tag.findall("val"):
                row.extend([value.attrib.get("name", "value"), value.attrib["val"]])
            assert all(not any(ch in field for ch in "\r\n\t") for field in row)
            yield row


def generate(read, output):
    rows = []
    for line in MANIFEST.read_text(encoding="utf-8").splitlines():
        expected, name = line.split()
        data = read(name)
        actual = sha1(f"blob {len(data)}\0".encode() + data).hexdigest()
        if actual != expected:
            raise ValueError(f"Different revision of {name}")
        rows.extend(extract(data))
    # Preserve annotation and attribute order for each declaration.
    rows.sort(key=lambda row: row[0])
    text = "".join("\t".join(row) + "\n" for row in rows)
    output.write_bytes(text.encode("utf-8"))
    print(len(rows), "annotations on", len({row[0] for row in rows}), "declarations")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sources", type=Path, help="Public resources directory or equivalent ZIP")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.sources.is_dir():
        generate(lambda name: (args.sources / name).read_bytes(), args.output)
    else:
        with ZipFile(args.sources) as archive:
            generate(archive.read, args.output)
