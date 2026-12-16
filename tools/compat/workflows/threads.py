"""Debug a Java 8 application through launch, suspension, inspection and exit."""
import debug_cases
from .paging import start, FILE
from .plan import Plan

extend = debug_cases.extend


def cases(root):
    debug_cases.verify(root)
    p = Plan()
    session = start(p, 28)
    memory = 'jvm_debug_memory_'
    snapshot = p.add(memory + 'class_snapshot', includePackagePrefixes=['sample.'], gcBefore=False)
    p.add('xdebug_run_to_line', filePath=FILE, line=19, timeout=20000)
    group = p.add('xdebug_get_threads', offset=0, limit=2)
    p.add('xdebug_get_stack', threadId=group('threads', 0, 'id'))
    p.add('xdebug_get_process_output', startLine=0, maxLines=1)
    p.add('xdebug_get_frame_values', frameIndex=0)
    p.add('xdebug_get_value_by_path', path=['box', 'count'])
    p.add('xdebug_set_variable', path=['box', 'count'], newValue='24')
    p.add('xdebug_evaluate_expression', expression='box.count + 1')
    for enabled in [True, False]:
        p.add('xdebug_set_breakpoints_muted', muted=enabled)
    p.add('jvm_debug_get_thread_dump', count=1, timeout=10000)
    p.add('xdebug_list_breakpoints')
    delta = p.add(memory + 'class_snapshot', includePackagePrefixes=['sample.'],
          baselineId=snapshot('snapshotId'), gcBefore=False)
    instances = p.add(memory + 'get_instances', typeHandle=delta('classes', 0, 'typeHandle'),
                      limit=2)
    handle = instances('instances', 0, 'handle')
    p.add(memory + 'read_fields', reads=[dict(handle=handle, fieldPath='count')])
    p.add(memory + 'closest_gc_roots', objectHandles=[handle])
    p.add(memory + 'get_instances', typeHandle='missing')
    p.add(memory + 'read_fields', reads=[dict(handle='missing', fieldPath='count')])
    p.add(memory + 'closest_gc_roots', objectHandles=['missing'])
    method = p.add('jvm_debug_set_method_breakpoint', classPattern='sample.Watch',
                   methodName='sideEffect', enabled=False)
    exc = p.add('jvm_debug_set_exception_breakpoint',
                exceptionClass='java.lang.IllegalArgumentException', enabled=False)
    p.add('jvm_debug_list_method_breakpoints')
    p.add('jvm_debug_list_exception_breakpoints')
    p.add('xdebug_list_breakpoints')
    for result in [method, exc]:
        p.add('xdebug_remove_breakpoints',
              breakpoints=[dict(breakpointId=result('breakpointId'), owner='agent')])
    p.add('jvm_debug_list_method_breakpoints')
    p.add('jvm_debug_list_exception_breakpoints')
    p.add('xdebug_run_to_line', filePath=FILE, line=22, timeout=20000)
    p.add('xdebug_get_frame_values', frameIndex=1)
    p.add('xdebug_get_process_output')
    p.add('xdebug_get_process_output', startLine=0, maxLines=1)
    p.add('xdebug_evaluate_expression', expression='box.count')
    p.add('xdebug_control_session', action='STEP_OVER', timeout=15000)
    p.add('xdebug_get_stack', limit=1)
    p.add('xdebug_get_process_output', startLine=1)
    p.add('xdebug_get_debugger_status')
    p.add('xdebug_list_breakpoints', filePath=FILE)
    p.add('xdebug_control_session', action='RESUME', timeout=15000)
    p.add('xdebug_get_debugger_status')
    p.add('xdebug_get_process_output')
    p.add('xdebug_get_process_output', sessionId=session, startLine=0, maxLines=2)
    p.add('xdebug_get_process_output', sessionId=session, startLine=2, maxLines=1)
    p.add('xdebug_get_process_output', sessionId=session, startLine=8)
    p.add('xdebug_get_threads')
    p.add('xdebug_get_stack')
    p.add('xdebug_control_session', action='RESUME', timeout=1000)
    return p
