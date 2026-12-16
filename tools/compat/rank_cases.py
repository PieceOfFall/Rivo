"""Java 8 names for testing result ordering independently of matching."""
from pathlib import Path

STORES = ('Store', 'BookStore', 'AppStore', 'Buyer', 'Calendar', 'CartManager',
          'Callback', 'BuyerService', 'Xs', 'Purchases', 'MidBookStore', 'UppercaseHTTPStore')
FIELDS = ('OWNER_NAME', 'ownerName', 'getName', 'OWNER_FIRST_NAME', 'NAME',
          'name', 'nameValue', 'FirstName', 'userName', 'SYS_NAME', 'zName', 'addressName')
CAPITALS = ('SampleResult', 'sampleRecord', 'systemReader', 'ScopeReader', 'SuperRecord',
            'XMLSequenceReader', 'SecondRelease', 'sessionResponse', 'SpringRepo')
LABELS = ('HttpStore', 'HttpURLService', 'User', 'UserService', 'UserAdmin', 'RestClient',
          'HttpClient', 'HttpURLClient', 'AdvancedHttpClient', 'UserProfile', 'UserServiceImpl')


def sources():
    for name in STORES:
        yield Path('src/demo') / (name + '.java'), (
            f'package demo;\npublic class {name} {{\n'
            '    public void fetchItem() {}\n'
            '    public void reset() {}\n'
            '    public void getName() {}\n}\n')
    for name in CAPITALS:
        yield Path('src/region') / (name + '.java'), (
            f'package region;\npublic class {name} {{}}\n')
    yield Path("src/lookup/Survey.java"), (
        'package lookup;\npublic class Survey {\n' +
        ''.join(f'    private String {name};\n' for name in FIELDS) + '}\n')
    for name in LABELS:
        yield Path('src/probe') / (name + '.java'), (
            f'package probe;\npublic class {name} {{\n'
            f'    public void tag{name}() {{}}\n}}\n')
    for label, ty in [('Balloon', 'double'), ('Circle', 'String'), ('Ripple', 'long'),
                      ('Point', 'int'), ('Loop', 'String'), ('Tree', 'boolean')]:
        yield Path('src/shapes') / (label + '.java'), (
            f'package shapes;\npublic class {label} {{\n'
            f'    public void sketch({ty} x) {{}}\n}}\n')


def extend(root):
    for path, text in sources():
        file = root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        with file.open('x', encoding='utf-8') as out:
            out.write(text)


ORDER = {
    'demo': ['Store.reset', 'reset', 'demo.reset', '*.reset', 'd.reset', 'D.r', 'demo.r',
             'Store#reset', 'BookStore.reset', 'S.reset', 'C.reset', 'Cart.reset', 'e.reset',
             '*ore.reset', 'Demo.Store.reset', 'demo.St.reset', 'Store.fI', 'St.fI', 'D.fI',
             'demo.fetchItem', '*.fetchItem', 'fetchItem', 'demo.getName'],
    'lookup': ['name', '*name', '*Name', 'Name', 'NAME', 'nA', 'Na', 'NA', 'na', 'N', 'n',
               'Name*', 'N*', 'N*m', 'oN', 'OWN', 'ON', 'Survey.name'],
    'region': ['SR', 'Sr', 'sr', 'sR', 's*r', 'S*R', 'r.SR', 'r.sR', 'region.sr', 'Re', 'R'],
    'probe': ['US', 'us', 'Use', 'USe', 'user', '*User', 'user*', 'UserService',
              'tUS', 'tagU', '*u*rs*', 'U*rs', '*U*RS', 'u*rs', 'Cl*t', '*Cl*t', 'tag',
              'probe.US', 'probe.us', '*Client', 'Service', 'Client', 'Http', 'HS'],
    'shapes': ['sketch', 's.sketch', 'shapes.sketch', '*.sketch', 'sketch*', 'sK', 'sk'],
}


def cases(root):
    for path, text in sources():
        assert (root / path).read_text(encoding='utf-8') == text
    for package, queries in ORDER.items():
        for q in queries:
            yield 'search_symbol', {'q': q, 'paths': ['src/' + package + '/']}
