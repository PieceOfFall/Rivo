"""Deterministic, Java 8-compatible ledger sources for the MCP benchmark."""
from pathlib import Path


def filename(index):
    return f'src/main/java/bench/Ledger{index:04d}.java'


def source(index, count, revision=0, broken=False):
    adjacent = (index + 1) % count
    lines = [
        'package bench;',
        '',
        f'public final class Ledger{index:04d} {{',
        f'    private final int scale = {index % 31 + 1};',
        '',
        '    public int price(int amount) {',
        '        return amount * scale;',
        '    }',
        '',
        f'    public int combine(Ledger{adjacent:04d} partner, int amount) {{',
        '        return partner.price(amount) + scale;',
        '    }',
        '',
    ]
    for j in range(14):
        lines += [
            f'    public int adjust{j:02d}(int amount) {{',
            f'        int limit = {j + 1} * scale;',
            '        int margin = amount - limit;',
            '        return Math.max(0, margin);',
            '    }',
            '',
        ]
    value = 'int missing = ' if broken else 'return scale;'
    lines += [f'    public int revision{revision:06d}() {{', f'        {value}', '    }}']
    assert len(lines) == 100
    return '\n'.join(lines) + '\n'


def create(root, count):
    assert count > 1
    Path(root, filename(0)).parent.mkdir(parents=True)
    for i in range(count):
        Path(root, filename(i)).write_text(source(i, count))
