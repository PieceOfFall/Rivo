"""Separate coverage selectors from file-level queries on compiled classes."""
from shutil import copytree

import debug_cases
from .plan import Plan

TYPES = ['entry.Start', 'entry.Local', 'helpers.Helper', 'sample.Greeting']
FILES = ['src/' + t.replace('.', '/') + '.java' for t in TYPES]


def extend(root):
    copytree(debug_cases.FIXTURES / 'coverage', root / 'src', dirs_exist_ok=True)


def cases(root):
    p = Plan()
    p.add('build_project', rebuild=True, timeout=90000)
    for hits in [True, False]:
        for filters in [dict(classNames=['entry.Start']), dict(packageNames=['helpers']),
                        dict(classNames=['unknown.Never'])]:
            run = p.add('coverage_run_configuration', filePath=FILES[0], line=6,
                        collectHitCounts=hits, timeout=60000, coverageLoadTimeout=30000,
                        **filters)
            handle = run('runId')
            for path in FILES:
                p.add('coverage_get_file', runId=handle, filePath=path)
            p.add('coverage_get_stats', runId=handle)
            p.add('coverage_get_stats', runId=handle, classNames=TYPES, filePaths=FILES,
                  packageNames=['entry', 'helpers'])
    return p
