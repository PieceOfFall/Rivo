"""Small deterministic source project for Java symbol search comparisons."""
from pathlib import Path

TYPES = {
    'Catalog': '''package app;

public interface Catalog {
    String findUser(String name);
    void reset();
}
''',
    'UserCatalog': '''package app;

public class UserCatalog implements Catalog {
    @Override
    public String findUser(String name) { return name; }
    public String findUser(long id) { return String.valueOf(id); }
    @Override
    public void reset() {}
    public static class HttpClient {
        public String sendRequest() { return "ok"; }
    }
}
''',
    'AdminCatalog': '''package app;

public class AdminCatalog extends UserCatalog {
    @Override
    public String findUser(String n) { return n.trim(); }
    public String findUser(long n, boolean exact) { return String.valueOf(n); }
}
''',
    'AltCatalog': '''package app;
public class AltCatalog implements Catalog {
    public String findUser(String name) { return name; }
    public void reset() {}
}
''',
    'UserService': '''package app;

public class UserService {
    public static final String USER_TABLE_NAME = "customer";
    private String displayName;
    public String getDisplayName() { return displayName; }
    public void setDisplayName(String name) { this.displayName = name; }
    public boolean getHTTPStatus() { return true; }
    public int parseUTF8Input(String text) { return text.length(); }
    public static int http2Status() { return 200; }
    public String findUser(String name) { return name; }
    public void reset() {}
}
''',
    'User': '''package app;

public class User {
    public String findUser(String name) { return name; }
    public int findUser(int id) { return id; }
}
''',
}
GROUPS = {
    'client': ('HttpClient', 'HttpConnection', 'XmlRequestBody', 'HTMLParser', 'HTTPServer',
               'HttpURLService', 'HealthCheck', 'OrderManager', 'AccountTest', 'UserService'),
    'service': ('SimpleHttpClient', 'RestClient', 'XMLStreamReader', 'UserAccount', 'UserServiceImpl',
                'SampleRecord', 'systemRunner', '用户服务', 'Order_Entry', 'Item2Data'),
}


def sources():
    for name, text in TYPES.items():
        yield Path(f'src/app/{name}.java'), text
    for group, names in GROUPS.items():
        for name in names:
            path = Path('src') / group / (name + '.java')
            yield path, f'package {group};\npublic class {name} {{\n    public void tag{name}() {{}}\n}}\n'


def extend(root):
    for path, text in sources():
        file = root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        with file.open('x', encoding='utf-8') as f:
            f.write(text)


def verify(root):
    for path, text in sources():
        assert (root / path).read_text(encoding='utf-8') == text, f'Changed {path}'

QUERIES = (
    'Catalog', 'UserCatalog', 'AdminCatalog', 'AltCatalog', 'Catalog.findUser',
    'UserCatalog.findUser', 'AdminCatalog.findUser', 'AltCatalog.findUser',
    'app.Catalog.findUser', 'app.UserCatalog.findUser', 'app.AdminCatalog.findUser',
    'app.AltCatalog.findUser', 'findUser', 'findU', 'find', 'fU', 'fu', '*User', '*findUser',
    '*.findUser', 'a.fU', 'app.findUser', 'Catalog#findUser', 'UserCatalog#findUser', 'UC.fU',
    'C.fU', 'a.C.fU', 'a.UC.fU', '*.fU', 'reset', 'app.reset', 'Catalog.reset',
    'UserCatalog.reset', '*.reset', 'format', 'Greeting.format', 'Greeting#format', 'format*',
    '*format', 'Formatter.format', '*rmat', 'HttpClient', 'HC', 'hC', 'hc', 'HCl', 'HTC',
    'hcl', 'http Cli', 'Client', '*Client', '*client', 'H*C', 'H**C', 'H*c', 'H*C*', 'HC*',
    '*Cl*t', '*Clt', 'Cl*t', '*Cl*', '*Cl*e', '*Cl*en', '*Client*', '*HC', '*HC*', '*H*C*',
    'c.HC', 'client.HC', 'client.HttpClient', 'Client.HttpClient', 'client.HC.tHC', 'UC.HC',
    'UserCatalog.HttpClient', 'HttpClient.sendRequest', 'HC.sR', 'sr', 'SR', 'sR', 'XML',
    'XRB', 'xrbo', 'HS', 'HP', 'HTP', 'HTSe', 'HUS', 'HUSe', 'USR', 'usr', 'US', 'us', 'USe',
    'userS', 'userse', 'svc', 'user service', 'user*vice', '*vice', '*ServiceImpl', 'UsrS',
    'u*rs', 'gDN', 'getDN', 'getHTTPStatus', 'getHS', 'gHS', 'gHttpS', 'putf', 'pUI', 'PU8I',
    'pU8I', 'UTN', 'USER_T', 'u_t_n', 'DisplayName', 'name', 'DN', 'dn', 'dN', 'dn*', '*name',
    '*Name', 'UserService#DN', 'UserService.get', 'us.get', 'app.US', 'app.User',
    'app.UserService', 'app.user.service', 'service.SR', 'client.*Service', 'u.s', '*U*.get',
    'UserService.get*', 'U*.gD', 'http2', 'H2S', 'h2s', 'i2d', 'I2D', 'OE', 'oe', 'O_E',
    'OE*', '用户', '服', '用服', '务', '户服', '用户服务', '用户*', '用户 服务', 'UserService ', ' UserService',
    ' UserService ', 'src/app/User.java', '*.java', 'app.', 'client.', 'A.f', '*Find*',
    'xyz??', 'Http?lient', 'HTTP*Status', 'SC#findUser', 'F#format',
)


def cases(root):
    verify(root)
    for q in QUERIES:
        yield 'search_symbol', {'q': q}
    for path in ('src/app', 'src/app/AdminCatalog.java', 'src/app/UserCatalog.java',
                 'src/client', 'src/service', 'src/sample'):
        for q in ('findUser', 'reset', 'HC', 'format', 'US'):
            yield 'search_symbol', {'q': q, 'paths': [path]}
