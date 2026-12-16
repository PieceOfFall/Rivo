"""Quick documentation on the Java 8 binary annotation project."""
from pathlib import Path
import re

from inspections.binary_annotations import BODIES, extend as extend


def cases(root):
    seen = set()
    for name, body in BODIES.items():
        path = Path('src/nulls') / (name + '.java')
        text = (root / path).read_text(encoding='utf-8')
        body = body.replace('\n', '\n        ')
        assert body in text
        for use in re.finditer(r'api\.([A-Z]\w*)(?:\.(\w+))?', body):
            owner, member = use.groups()
            for part, key in [(1, owner), (2, member)]:
                if not key:
                    continue
                # Keep constructor uses separate from class declarations, and
                # distinguish calls to overloaded methods.
                kind = name if name in ('Known', 'AcceptOverload', 'OldOverload', 'OldNew') else ''
                identity = owner, key, kind if member == key or not member else ''
                if identity in seen:
                    continue
                seen.add(identity)
                pos = text.index(body) + use.start(part)
                line = text.count('\n', 0, pos) + 1
                col = pos - text.rfind('\n', 0, pos)
                yield 'get_symbol_info', dict(filePath=str(path), line=line, column=col)
