"""Switch breakpoints immediately before resume and inspect output windows."""
import debug_cases
from .plan import Plan

extend = debug_cases.extend
FILE = 'src/sample/Watch.java'


def breakpoint(line):
    return dict(filePath=FILE, line=line, temporary=True, enabled=True, isLogMessage=False,
                isLogStack=False, isCaptureThreadDump=False, suspendPolicy='ALL')


def start(p, line):
    p.add('build_project', rebuild=True, timeout=90000)
    p.add('xdebug_set_breakpoints', breakpoints=[breakpoint(line)])
    launched = p.add('xdebug_start_debugger_session', filePath=FILE, line=27,
                     programArguments='Ada Beta', graceWaitMs=20000, timeout=60000)
    return launched('sessionId')


def cases(root):
    debug_cases.verify(root)
    p = Plan()
    session = start(p, 16)
    current = p.add('xdebug_get_threads')
    for page in [dict(offset=0, limit=1), dict(offset=1, limit=1), dict(offset=99),
                 dict(offset=-1), dict(limit=0), dict(limit=-1), dict(limit=201), dict(limit=501)]:
        p.add('xdebug_get_threads', **page)
    for args in [dict(threadId=current('threads', 0, 'id')), dict(threadId='1'),
                 dict(threadId='missing'), dict(threadId='9999999'), dict(offset=-1),
                 dict(offset=1, limit=1), dict(offset=99), dict(limit=0), dict(limit=501)]:
        p.add('xdebug_get_stack', **args)
    for page in [{}, dict(startLine=-1), dict(startLine=2), dict(maxLines=-2),
                 dict(maxLines=0), dict(maxLines=50001)]:
        p.add('xdebug_get_process_output', **page)
    p.add('xdebug_set_breakpoints', breakpoints=[breakpoint(19)])
    p.add('xdebug_control_session', action='RESUME', timeout=15000)
    p.add('xdebug_get_stack')
    p.add('xdebug_control_session', action='RESUME', timeout=15000)
    p.add('xdebug_get_debugger_status')
    for page in [{}, dict(startLine=1), dict(startLine=-1), dict(startLine=2, maxLines=1),
                 dict(startLine=99), dict(maxLines=-1), dict(maxLines=0), dict(maxLines=1),
                 dict(maxLines=10001), dict(maxLines=2147483647)]:
        p.add('xdebug_get_process_output', sessionId=session, **page)
    return p
