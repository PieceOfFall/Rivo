"""Java 8 declaration, parameter and type annotations without source attachments."""
from functools import partial
from pathlib import Path

from javac import fixture
from . import null_cases

BODIES = {
    'Possible': 'return api.Rules.lookup(args[0]).length();',
    'Checked': 'String s=api.Rules.lookup(args[0]);if(s==null) return 0;return s.length();',
    'Known': 'return api.Rules.lookup(1)==null ? 0:1;',
    'Runtime': 'return api.Rules.runtime(args[0]).length();',
    'AcceptFirst': 'api.Rules.accept(null,args[0]);return 0;',
    'AcceptSecond': 'api.Rules.accept(args[0],null);return 0;',
    'AcceptOverload': 'api.Rules.accept(1,null);return 0;',
    'AcceptRuntime': 'api.Rules.both(null,args[0]);return 0;',
    'AcceptNullable': 'String s=api.Rules.lookup(args[0]);api.Rules.accept(s,s);return 0;',
    'Presence': 'String s=api.Rules.lookup(args[0]);api.Rules.present(s);return s.length();',
    'PresenceNull': 'api.Rules.present(null);return 0;',
    'SpringGuard': 'String s=api.Rules.lookup(args[0]);api.Rules.required(s);return s.length();',
    'SpringFails': 'api.Rules.required(null);return 0;',
    'Check': 'String s=api.Rules.lookup(args[0]);api.Rules.check(s!=null,"x");return s.length();',
    'CheckReverse': 'String s=api.Rules.lookup(args[0]);api.Rules.check(s==null,"x");return s.length();',
    'Predicate': 'String s=api.Rules.lookup(args[0]);if(api.Rules.absent(s))return 0;return s.length();',
    'PredicateReverse': 'String s=api.Rules.lookup(args[0]);if(api.Rules.absent(s))return s.length();return 0;',
    'FromNull': 'return api.Rules.normalize(null).length();',
    'Normal': 'return api.Rules.normalize("x").length();',
    'Identity': 'return api.Rules.copy(null).length();',
    'Pure': 'api.Rules.score(args[0]);return 0;',
    'Effect': 'api.Rules.record(args[0]);return 0;',
    'Return': 'api.Rules.select(args[0]);return 0;',
    'ClassReturn': 'api.Service.find(args[0]);return 0;',
    'OptOut': 'api.Service.record(args[0]);return 0;',
    'Array': 'return api.Arrays.array().length;',
    'ArrayRequired': 'return api.Arrays.required()==null?1:0;',
    'Components': 'return api.Arrays.elements()[0].length();',
    'Rows': 'return api.Arrays.rows()[0].length;',
    'Cells': 'return api.Arrays.cells()[0][0].length();',
    'PassArray': 'api.Arrays.accept(null);return 0;',
    'PassComponents': 'api.Arrays.onlyComponents(null);return 0;',
    'GenericList': 'return api.Arrays.items().size();',
    'GenericArgument': 'api.Arrays.addAll(null);return 0;',
    'TypeResult': 'return api.Arrays.value().length();',
    'TypeArgument': 'return api.Arrays.text(null).length();',
    'Old': 'return api.Rules.old(args[0]);',
    'OldOverload': 'return api.Rules.old(1);',
    'OldGeneric': 'return api.Rules.instance(args[0]).length();',
    'OldVarargs': 'return api.Rules.extra("a","b");',
    'OldMultiple': 'api.Rules.mix(args[0],1);return 0;',
    'OldNoArgs': 'api.Rules.simple();return 0;',
    'OldField': 'return api.Rules.LEGACY;',
    'OldClass': 'return api.Legacy.run();',
    'OldNew': 'return new api.Legacy().hashCode();',
    'Suppressed': '//noinspection deprecation\nreturn api.Rules.old(args[0]);',
}

FIXTURE = Path(__file__).resolve().parents[3] / 'tests/fixtures/inspections'


def attach(root, java_home=None):
    sources = sorted((FIXTURE / 'binary').rglob('*.java'))
    for sub in ('type_use', 'contracts'):
        sources.extend(sorted((FIXTURE / sub / 'org').rglob('*.java')))
    return fixture.attach(root, sources, java_home)


def extend(root, java_home=None):
    dest = attach(root, java_home)
    null_cases.extend(root, bodies=BODIES)
    return dest


cases = partial(null_cases.cases, bodies=BODIES)
