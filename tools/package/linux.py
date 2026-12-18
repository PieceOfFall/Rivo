"""Package the checked-in project and a locally built Linux x86_64 executable.

Thin compatibility wrapper around tools/package/build.py.
"""
import argparse
from pathlib import Path
from build import ROOT, package as build_package


def package(out):
    return build_package(out, expected_platform='linux-x86_64')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, default=ROOT / 'dist', nargs='?')
    package(parser.parse_args().output.resolve())
