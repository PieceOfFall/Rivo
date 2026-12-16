"""Project generators and quick documentation requests share one option registry."""
from . import annotation_docs, library_docs, metadata_docs, sdk_docs

SUITES = {
    'library-docs': library_docs,
    'sdk-docs': sdk_docs,
    'annotation-docs': annotation_docs,
    'metadata-docs': metadata_docs,
    'hidden-contract-docs': metadata_docs.Hidden,
}


def options(group):
    for flag, suite in SUITES.items():
        group.add_argument('--' + flag, dest='navigation', action='store_const',
                           const=suite, help=suite.__doc__.splitlines()[0])
