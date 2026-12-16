"""Stateful probes for throwaway projects run in two independent servers."""
from . import branches, changes, conversion, coverage, data, depth, dialects, host, inspections, migration, paging, records, scope, sources, threads
from .plan import resolve as resolve

SUITES = {suite.__name__.split('.')[-1]: suite for suite in (
    branches, changes, conversion, coverage, data, depth, dialects, host, inspections, migration, paging, records, scope, sources, threads,
)}


KOTLIN_WORKFLOWS = {'conversion', 'migration'}


def options(group):
    group.add_argument('--workflow', choices=SUITES,
                       help='Run a workflow on a fresh sample with the same --workflow option')
