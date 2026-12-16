"""Compare line ranges, status, hit counts and grouped coverage statistics."""
import debug_cases
from .plan import Plan

FILE = 'src/demo/Trial.java'


def extend(root):
    path = root / FILE
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text((debug_cases.FIXTURES / 'Trial.java').read_text(encoding='utf-8'),
                    encoding='utf-8')


def cases(root):
    p = Plan()
    p.add('build_project', rebuild=True, timeout=90000)
    for tool, args in [('status', {}), ('file', dict(filePath=FILE)), ('stats', {})]:
        p.add('coverage_get_' + tool, runId='bad-id', **args)
    for hits in (True, False):
        run = p.add('coverage_run_configuration', filePath=FILE, line=7, collectHitCounts=hits,
                    packageNames=['demo'], timeout=60000, coverageLoadTimeout=30000)
        run_id = run('runId')
        p.add('coverage_get_status', runId=run_id)
        for file in [FILE, 'src/sample/Greeting.java', 'src/Missing.java', 'notes.txt']:
            p.add('coverage_get_file', runId=run_id, filePath=file)
        for selectors in [
                {}, dict(packageNames=['demo']), dict(classNames=['demo.Trial']),
                dict(filePaths=[FILE, 'missing.java']), dict(packageNames=['other']),
                dict(classNames=['sample.Missing'], filePaths=[FILE], packageNames=['demo'])]:
            p.add('coverage_get_stats', runId=run_id, **selectors)
    p.add('coverage_run_configuration', configurationName='NoSuchConfiguration')
    return p
