"""JDK 8 parameter flow, overloaded contracts and common assertions."""
from functools import partial
from pathlib import Path

from . import contract_cases
from . import null_cases
from . import type_use_cases


BODIES = {
    'Argument': 'return s.length();',
    'GuardReturn': 'if(s==null) return 0; return s.length();',
    'GuardBad': 'if(s!=null) return 0; return s.length();',
    'GuardLength': 'return s==null ? 0 : s.length();',
    'Replace': 's="ok"; return s.length();',
    'Partial': 'if(System.nanoTime()>0) s="ok"; return s.length();',
    'CopyParameter': 'String t=s; return t.length();',
    'GuardCopy': 'String t=s; if(t==null) return 0; return s.length();',
    'NullableArg': 'return Guard.use(s);',
    'Conditional': 'return (s==null ? "" : s).length();',
    'Lambda': 'java.util.function.IntSupplier f=()->s.length(); return f.getAsInt();',
    'ParameterAssertion': 'assert s!=null; return s.length();',
    'ObjectsCheck': 'java.util.Objects.requireNonNull(s); return s.length();',
    'OverloadString': 'Assert.state(s!=null, "missing"); return s.length();',
    'OverloadSupplier': 'Assert.state(s!=null, () -> "missing"); return s.length();',
    'OverloadCapture': 'Assert.state(s!=null, () -> "missing " + s); return s.length();',
    'OverloadBoth': 'Assert.state(s!=null && !s.isEmpty(), () -> "missing"); return s.length();',
    'OverloadOld': 'Assert.notNull(s); return s.length();',
    'NotNullSupplier': 'Assert.notNull(s, () -> "missing"); return s.length();',
    'NotNullString': 'Assert.notNull(s, "missing"); return s.length();',
    'OverloadReversed': 'Assert.state(s==null, () -> "unexpected"); return s.length();',
    'JunitNotNull': 'assertNotNull(s); return s.length();',
    'JunitNull': 'assertNull(s); return s.length();',
    'JunitTrue': 'assertTrue(s!=null); return s.length();',
    'JunitFalse': 'assertFalse(s==null); return s.length();',
    'JunitFully': 'org.junit.jupiter.api.Assertions.assertNotNull(s); return s.length();',
    'AssertJ': 'assertThat(s).isNotNull(); return s.length();',
    'AssertJContext': 'assertThat(s).as("text").isNotNull(); return s.length();',
    'AssertJDescription': 'assertThat(s).describedAs("text %s", "id").isNotNull(); return s.length();',
    'AssertJNull': 'assertThat(s).isNull(); return s.length();',
    'AssertJMaybe': 'assertThat(s).isEqualTo(System.getenv("KEY")); return s.length();',
    'AssertJReset': 'assertThat(s).isNotNull(); s=null; return s.length();',
    'AssertJCondition': 'if(System.nanoTime()>0) assertThat(s).isNotNull(); return s.length();',
    'AssertJOther': 'assertThat("other").isNotNull(); return s.length();',
    'ComponentArray': ('@Nullable String[] s', 'args', 'return s.length;'),
    'OuterArray': ('String @Nullable [] s', 'args', 'return s.length;'),
    'Matrix': ('String [] @Nullable [] s', 'new String[][]{args}', 'return s.length;'),
    'ArrayElement': ('@Nullable String[] s', 'args', 'return s[0].length();'),
    'Postfix': ('String s @Nullable []', 'args', 'return s.length;'),
    'NonNullArg': ('@NonNull String s', 'args[0]', 'return s==null ? 0 : 1;'),
    'RequireArg': ('@NonNull String s', 'args[0]', 'if(s==null) throw new IllegalArgumentException(); return s.length();'),
    'NotNullArg': ('@org.jetbrains.annotations.NotNull String s', 'args[0]', 'return s==null?0:1;'),
    'NullableJetBrains': ('@org.jetbrains.annotations.Nullable String s', 'args[0]', 'return s.length();'),
    'UnknownArg': ('String s', 'args[0]', 'return s.length();'),
    'UnboxArg': ('@Nullable Integer s', 'args.length', 'return s;'),
    'VarargsArray': ('@Nullable String... s', 'args', 'return s.length;'),
    'UnboxGuard': ('@Nullable Integer s', 'args.length', 'return s==null?0:s;'),
    'NonNullReturn': ('@Nullable String s', 'args[0]', 'return s;'),
    'BadReturn': ('String s', 'args[0]', 'return null;'),
    'GoodReturn': ('@Nullable String s', 'args[0]', 'return s==null ? "" : s;'),
}


def sources(bodies):
    for name, row in bodies.items():
        param, argument, body = ('@Nullable String s', 'args[0]', row) if isinstance(row, str) else row
        result = '@NonNull String' if name in ('NonNullReturn', 'BadReturn', 'GoodReturn') else 'int'
        call = f'run({argument})' + ('.length()' if result != 'int' else '')
        imports = ['org.jspecify.annotations.' + n for n in ('Nullable', 'NonNull')
                   if '@' + n in param or '@' + n in result]
        if 'Assert.' in body:
            imports.append('org.springframework.util.Assert')
        if 'assertThat(' in body:
            imports.append('static org.assertj.core.api.Assertions.assertThat')
        for method in ['assertNull', 'assertNotNull', 'assertTrue', 'assertFalse']:
            if body.startswith(method + '('):
                imports.append('static org.junit.jupiter.api.Assertions.' + method)
        header = ''.join(f'import {i};\n' for i in imports)
        yield Path('src/nulls') / (name + '.java'), f"""package nulls;
{header}
public class {name} {{
    public static void main(String[] args) {{
        System.exit({call});
    }}

    static {result} run({param}) {{
        {body}
    }}
}}
"""


FIXTURE = Path(__file__).resolve().parents[3] / 'tests/fixtures/inspections/parameters'
LIBRARY = {**contract_cases.LIBRARY, **type_use_cases.LIBRARY,
           **{str(p.relative_to(FIXTURE)): p.read_text(encoding='utf-8')
              for p in sorted(FIXTURE.rglob('*.java'))}}

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=sources)
