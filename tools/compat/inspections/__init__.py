"""One option registry shared by project generation and IDEA MCP comparison."""
from . import (
    assertion_results, assignment_cases, binary_annotations, cast_cases,
    cast_contexts, contract_cases, control_cases, discarded_chains, edge_cases,
    getter_cases, guard_cases, library_assertions, loop_cases, null_cases,
    parameter_cases, result_cases, return_cases, statement_cases, string_cases,
    string_edge_cases, style_cases, type_use_cases, write_only,
)

SUITES = {
    'nulls': null_cases,
    'guards': guard_cases,
    'getters': getter_cases,
    'contracts': contract_cases,
    'type-use': type_use_cases,
    'parameters': parameter_cases,
    'assignments': assignment_cases,
    'results': result_cases,
    'casts': cast_cases,
    'cast-contexts': cast_contexts,
    'discarded-chains': discarded_chains,
    'return-contracts': return_cases,
    'assertion-results': assertion_results,
    'write-only': write_only,
    'style': style_cases,
    'declaration-edges': edge_cases,
    'control': control_cases,
    'statements': statement_cases,
    'loops': loop_cases,
    'strings': string_cases,
    'string-edges': string_edge_cases,
    'assertion-libraries': library_assertions,
    'binary-annotations': binary_annotations,
}


def options(group):
    for flag, suite in SUITES.items():
        group.add_argument('--' + flag, dest='inspection', action='store_const',
                           const=suite, help=suite.__doc__.splitlines()[0])
