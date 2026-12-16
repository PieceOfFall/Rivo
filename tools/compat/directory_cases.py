"""Check how a freshly created Java directory is enumerated at size thresholds."""
from pathlib import Path
import random
import string

SIZES = (3, 5, 8, 12, 13, 16, 24, 25, 32, 33, 42, 48, 49, 56, 63, 64, 65, 120, 180)


def sources():
    names = random.Random(9177)
    for size in SIZES:
        package = f'pkg{size}'
        for _ in range(size):
            name = 'Sketch' + ''.join(names.choices(string.ascii_letters, k=8))
            path = Path('src') / package / (name + '.java')
            yield path, f'package {package};\npublic class {name} {{}}\n'


def extend(root):
    for path, text in sources():
        file = root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        with file.open('x', encoding='utf-8') as f:
            f.write(text)


def cases(root):
    for path, text in sources():
        assert (root / path).read_text(encoding='utf-8') == text, f'Changed {path}'
    for size in SIZES:
        yield 'search_file', {'q': '*.java', 'paths': [f'src/pkg{size}']}
