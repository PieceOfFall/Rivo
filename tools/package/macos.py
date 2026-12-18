"""Package the checked-in project and a locally built macOS executable.

Supports both Apple Silicon (macos-arm64) and Intel (macos-x86_64).
"""
import argparse
from pathlib import Path
from build import ROOT, package as build_package


def package(out, allow_dirty=False):
    return build_package(out, expected_os='Darwin', allow_dirty=allow_dirty)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, default=ROOT / 'dist', nargs='?')
    parser.add_argument(
        '--allow-dirty',
        action='store_true',
        help='allow uncommitted build inputs for local smoke verification',
    )
    args = parser.parse_args()
    package(args.output.resolve(), allow_dirty=args.allow_dirty)
