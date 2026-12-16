"""Cover both hit and missed branches of a Java 8 switch."""
from pathlib import Path

import debug_cases
from .plan import Plan

FILE = 'src/demo/Choices.java'


def extend(root):
    path = root / FILE
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text((debug_cases.FIXTURES / Path(FILE).name).read_text(encoding='utf-8'),
                    encoding='utf-8')


def cases(root):
    p = Plan()
    p.add('build_project', rebuild=True, timeout=90000)
    for hits in [True, False]:
        run = p.add('coverage_run_configuration', filePath=FILE, line=21,
                    classNames=['demo.Choices'], collectHitCounts=hits,
                    timeout=60000, coverageLoadTimeout=30000)
        args = dict(runId=run('runId'))
        p.add('coverage_get_file', **args, filePath=FILE)
        p.add('coverage_get_stats', **args)
        p.add('coverage_get_stats', **args, classNames=['demo.Choices'],
              packageNames=['demo'], filePaths=[FILE])
    return p
