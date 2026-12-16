"""Exercise host integration discovery and reject a nonexistent debug target."""
from .plan import Plan


def extend(root):
    # No editor session, browser or live target is needed.
    assert (root / 'sample.iml').is_file()


def cases(root):
    p = Plan()
    p.add('air_set_session_title', title='Rivo local comparison')
    p.add('get_chrome_connect_cli')
    p.add('prepare_chrome_auto_connect')
    p.add('xdebug_get_debugger_status')
    p.add('xdebug_attach_to_process', pid=2147483647, timeout=1000)
    p.add('xdebug_get_debugger_status')
    p.add('xdebug_control_session', sessionId='missing', action='PAUSE', timeout=1000)
    return p
