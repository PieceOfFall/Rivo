"""Java 8 TYPE_USE annotation positions for null flow."""
from functools import partial
from pathlib import Path

from . import null_cases

BODIES = {
    'Scalar': 'return Types.maybe().length();',
    'Qualified': 'return Types.qualified().length();',
    'ElementsLength': 'return Types.elements().length;',
    'ArrayLength': 'return Types.array().length;',
    'ElementsLoad': 'return Types.elements()[0].length();',
    'ArrayLoad': 'return Types.array()[0].length();',
    'UseOuterOnly': 'return Types.outerOnly()[0].length();',
    'UseElementsOnly': 'return Types.elementsOnly()[0].length();',
    'MatrixRow': 'return Types.rows()[0].length;',
    'MatrixTable': 'return Types.table()[0].length;',
    'MatrixCell': 'return Types.cells()[0][0].length();',
    'CellsOuter': 'return Types.cells().length;',
    'OuterTrailing': 'return Types.trailing().length;',
    'ElementsTrailing': 'return Types.trailingElements().length;',
    'NumbersArray': 'return Types.numbers().length;',
    'TestValues': 'return Types.values()==null?1:0;',
    'TestRequired': 'return Types.required()==null?1:0;',
    'GenericTypeArgument': 'return Types.names().size();',
    'ArgumentArray': 'return Types.count(null);',
    'ArgumentElements': 'return Types.read(null);',
    'ArgumentMatrix': 'return Types.readMatrix(null);',
    'ArgumentTrailing': 'return Types.countMore(null);',
    'LocalElements': 'String[] a=Types.elements(); return a.length;',
    'LocalElement': 'String[] a=Types.elements(); return a[0].length();',
    'LocalArray': 'String[] a=Types.array(); return a.length;',
    'LocalChecked': 'String[] a=Types.array(); if (a==null) return 0; return a.length;',
    'LocalItem': 'String s=Types.elements()[0]; return s.length();',
    'LocalGuard': 'String s=Types.elements()[0]; if (s==null) return 0; return s.length();',
    'LocalCopy': 'String[] a=Types.elements(); String[] b=a; return b[0].length();',
    'LocalReset': 'String[] a=Types.elements(); a=args; return a[0].length();',
    'LocalMutated': 'String[] a=Types.elements(); a[0]="ok"; return a[0].length();',
    'LocalTwo': 'String[] a=Types.elements(); a[1]="ok"; return a[0].length();',
    'LocalNonNull': 'String[] a=Types.required(); return a==null?0:1;',
    'LocalRow': 'String[][] a=Types.rows(); return a[0].length;',
    'LocalCell': 'String[][] a=Types.cells(); String[] b=a[0]; return b[0].length();',
}

FIXTURE = Path(__file__).resolve().parents[3] / 'tests/fixtures/inspections/type_use'
LIBRARY = {str(p.relative_to(FIXTURE)): p.read_text(encoding='utf-8')
           for p in sorted(FIXTURE.rglob('*.java'))}

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY)
