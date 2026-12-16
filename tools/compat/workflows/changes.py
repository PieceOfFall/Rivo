"""Exercise active list transitions on tracked changes in a local Git repo."""
from .plan import Plan

SOURCE = 'src/sample/Greeting.java'
MESSAGE = 'resources/message.txt'


def extend(root):
    for path in (SOURCE, MESSAGE):
        with (root / path).open('a', encoding='utf-8') as f:
            f.write('\nchanged\n' if path == MESSAGE else '\n// pending\n')


def cases(root):
    p = Plan()
    p.add('get_repositories')
    for args in [{}, dict(limit=1), dict(includeUntracked=False),
                 dict(repositoryPathRelativeToProject='.'), dict(limit=0), dict(limit=-1)]:
        p.add('git_status', **args)
    lists = 'get_changelists'
    create = 'create_changelist'
    active = 'set_active_changelist'
    delete = 'delete_changelist'
    move = 'move_changes_to_changelist'
    p.add(lists, includeFiles=True)
    p.add(lists, includeFiles=True, maxFilesPerChangelist=1)
    p.add(lists, includeFiles=True, maxFilesPerChangelist=0)
    p.add(create, name='   ')
    p.add(create, name='Feature', comment='Local work')
    p.add(create, name='Feature', activate=True)
    p.add(lists)
    p.add(active, name='Feature')
    p.add(active, name='missing')
    p.add(delete, name='Feature')
    p.add(move, changeListName='Feature', files=[])
    p.add(move, changeListName='Feature', files=['notes.txt'])
    p.add(move, changeListName='Feature', files=['does-not-exist.java'])
    p.add(move, changeListName='Missing', files=[MESSAGE], createIfMissing=False)
    p.add(move, changeListName='Feature', files=[SOURCE, 'notes.txt', SOURCE])
    p.add(lists, includeFiles=True)
    p.add(move, changeListName='Review', files=[MESSAGE], comment='Moved')
    p.add(lists, includeFiles=True)
    p.add(active, name='Changes')
    p.add(delete, name='Review')
    p.add(delete, name='Feature')
    p.add(delete, name='Feature')
    p.add(lists, includeFiles=True)
    p.add(active, name='  ')
    p.add(delete, name='   ')
    p.add('git_status')
    return p
