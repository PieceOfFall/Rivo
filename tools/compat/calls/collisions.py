"""Measure short-name windows on unrelated project classes with identical signatures."""
MEMBERS = """
cartTotal code getCode name length size read readLine add set get put
write close create print text key count weight value query list parse
resolve execute load apply find format run call filter loadCart
""".split()


def source(package, value):
    methods = '\n'.join(
        f'    public int {name}(long item) {{ return {value}; }}'
        for name in MEMBERS
    )
    return f"package {package};\npublic class Basket {{\n{methods}\n}}\n"


def extend(root):
    for value, package in enumerate(('east', 'west')):
        file = root / 'src' / package / 'Basket.java'
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(source(package, value), encoding='utf-8')


def cases(root):
    for value, package in enumerate(('east', 'west')):
        file = root / 'src' / package / 'Basket.java'
        assert file.read_text(encoding='utf-8') == source(package, value)
    for owner in ['east.Basket', 'outside.Basket']:
        for name in MEMBERS:
            yield 'analyze_calls', dict(symbolFqn=f'{owner}.{name}(long)',
                                        analysisKind='OUTGOING_CALLS', depth=0, timeout=60000)
    for symbol in ['Basket.text', 'Basket.read', 'east.Basket.read', 'west.Basket.read',
                   'Basket.get', 'Basket.loadCart', 'loC', 'east.Basket.loC']:
        yield 'analyze_calls', dict(symbolFqn=symbol, analysisKind='OUTGOING_CALLS',
                                    depth=0, timeout=60000)
