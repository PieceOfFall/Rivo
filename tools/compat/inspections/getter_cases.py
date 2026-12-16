"""Java 8 guards on repeated field getters, pure calls and mutations."""
from functools import partial
from pathlib import Path

from . import contract_cases, null_cases

FIXTURE = Path(__file__).resolve().parents[3] / 'tests/fixtures/inspections/getters/Holder.java'
LIBRARY = {k: v for k, v in contract_cases.LIBRARY.items() if k.startswith('org/jetbrains/')}
LIBRARY['nulls/Holder.java'] = FIXTURE.read_text(encoding='utf-8')


def guarded(method, follow=None, between=''):
    return (f'if (h.{method} == null) return 0;\n' + between +
            f'return h.{follow or method}.length();')


EXAMPLES = {
    'Unguarded': 'return h.getName().length();',
    'Field': guarded('getName()'),
    'Plain': guarded('read()'),
    'Initial': guarded('getInitial()'),
    'Volatile': guarded('getPending()'),
    'Shared': 'if (Holder.getShared() == null) return 0; return Holder.getShared().length();',
    'OverloadedGetter': guarded('get()'),
    'WithIndex': guarded('get(0)'),
    'Pure': guarded('trim()'),
    'PureIndex': guarded('lookup(0)'),
    'MismatchedIndex': guarded('lookup(0)', 'lookup(1)'),
    'OtherIndex': guarded('get()', 'get(1)'),
    'DifferentRead': guarded('getName()', 'read()'),
    'SideEffects': guarded('take()'),
    'Cleared': guarded('getName()', between='h.clear();\n'),
    'ClearedAlias': guarded('getName()', between='Holder a = h; a.clear();\n'),
    'Argument': guarded('getName()', between='Holder.change(h);\n'),
    'Unrelated': guarded('getName()', between='Holder.consume(args);\n'),
    'OtherObject': 'Holder b = Holder.make(new String[0]); if (h.getName() == null) return 0; return b.getName().length();',
    'Reassign': guarded('getName()', between='h = Holder.make(new String[0]);\n'),
    'FinalCleared': guarded('getInitial()', between='h.clear();\n'),
    'Alias': 'Holder a = h; if (h.getName() == null) return 0; return a.getName().length();',
    'GuardAnd': 'return h.getName() != null && h.getName().isEmpty() ? 1 : 0;',
    'GuardOr': 'return h.getName() == null || h.getName().isEmpty() ? 1 : 0;',
    'GuardTernary': 'return h.getName() == null ? 0 : h.getName().length();',
    'GuardLoop': 'if (h.getName() == null) return 0; for (String arg : args) if (h.getName().equals(arg)) return 1; return 0;',
    'LoopClear': 'if (h.getName() == null) return 0; for (String arg : args) if (arg.isEmpty()) h.clear(); return h.getName().length();',
    'KnownNull': 'if (h.getName() != null) return 0; return h.getName().length();',
    'Required': 'java.util.Objects.requireNonNull(h.getName()); return h.getName().length();',
    'Compared': 'if (java.util.Objects.isNull(h.getName())) return 0; return h.getName().length();',
    'Asserted': 'assert h.getName() != null; return h.getName().length();',
    'Repeated': 'if (h.getName() == null) return 0; if (h.getName() == null) return -1; return 1;',
    'Lazy': 'if(h.getName()==null)return 0; java.util.function.IntSupplier length=()->h.getName().length(); return length.getAsInt();',
    'TwoReads': 'int n=h.getName().length(); return n + h.getName().length();',
    'OneBranch': 'if (args.length > 0 && h.getName()==null) return 0; return h.getName().length();',
}

BODIES = {name: 'Holder h = Holder.make(args);\n' + code for name, code in EXAMPLES.items()}
extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY)
