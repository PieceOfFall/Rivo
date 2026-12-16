"""Exercise stack caps independently from thread pagination on JDK 8."""
import debug_cases
from .plan import Plan

FILE = 'src/demo/Deep.java'
OTHER = 'src/demo/Mutual.java'


def extend(root):
    path = root / FILE
    path.parent.mkdir(parents=True, exist_ok=True)
    for source in [FILE, OTHER]:
        (root / source).write_bytes((debug_cases.FIXTURES / (root / source).name).read_bytes())


def cases(root):
    p = Plan()
    p.add('build_project', rebuild=True, timeout=90000)
    point = dict(filePath=FILE, line=8, enabled=True, temporary=True, isLogMessage=False,
                 isLogStack=False, isCaptureThreadDump=False, suspendPolicy='ALL')
    p.add('xdebug_set_breakpoints', breakpoints=[point])
    launch = p.add('xdebug_start_debugger_session', filePath=FILE, line=11,
                   graceWaitMs=20000, timeout=60000)
    p.add('xdebug_get_stack')
    for limit in [1, 50, 199, 200, 201, 500, 501, 1000]:
        p.add('xdebug_get_stack', limit=limit)
    for offset in [1, 199, 200, 201, 500, 520, 521, 522, 523]:
        p.add('xdebug_get_stack', offset=offset, limit=2)
    p.add('xdebug_get_debugger_status', sessionId='missing')
    p.add('xdebug_control_session', action='RESUME', timeout=15000)
    for start in [0, 1, 2, 3, 4]:
        p.add('xdebug_get_process_output', sessionId=launch('sessionId'), startLine=start)
    p.add('xdebug_set_breakpoints', breakpoints=[dict(point, filePath=OTHER, line=6)])
    p.add('xdebug_start_debugger_session', filePath=OTHER, line=15,
          graceWaitMs=20000, timeout=60000)
    for offset, limit in [(0, 5), (0, 2000), (1197, 20), (1201, 1)]:
        p.add('xdebug_get_stack', offset=offset, limit=limit)
    p.add('xdebug_control_session', action='RESUME', timeout=15000)
    return p
