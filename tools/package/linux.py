"""Package the checked-in project and a locally built Linux executable.

This script does not sign, upload, or publish files. It requires Python 3.11+,
Cargo, Git, glibc Linux x86_64 and a clean set of tracked build inputs.
"""
import argparse
import gzip
import hashlib
import io
import json
from pathlib import Path
import platform
import subprocess
import tarfile
import tempfile


ROOT = Path(__file__).resolve().parents[2]


def git(*args):
    return subprocess.check_output(['git', *args], cwd=ROOT)


def checksum(path):
    with path.open('rb') as content:
        return hashlib.file_digest(content, 'sha256').hexdigest()


def package(out):
    if (platform.system(), platform.machine()) != ('Linux', 'x86_64'):
        raise SystemExit('Expected Linux on x86_64')
    dirty = git('status', '--porcelain', '--', 'Cargo.*', 'crates', 'src', 'build.rs', '.cargo')
    if dirty:
        raise SystemExit('Commit all changed build inputs before packaging')
    commit = git('rev-parse', 'HEAD').decode().strip()
    epoch = int(git('show', '-s', '--format=%ct', commit))
    build = subprocess.check_output(['cargo', 'build', '--release', '--locked', '--bin', 'rivo',
                                     '--message-format=json-render-diagnostics'], cwd=ROOT)
    outputs = [json.loads(line) for line in build.splitlines() if line.strip()]
    executable, = [Path(o['executable']) for o in outputs if o.get('executable')
                   and o['target']['name'] == 'rivo' and o['reason'] == 'compiler-artifact']
    version = subprocess.check_output([executable, '--version'], text=True).split()[1]
    base = f'rivo-{version}-{commit[:10]}-linux-x86_64'
    out.mkdir(exist_ok=True, parents=True)
    archive = out / (base + '.tar.gz')
    metadata = {'version': version, 'revision': commit, 'platform': 'linux-x86_64',
                'executable': 'bin/rivo', 'sha256': checksum(executable)}
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        staging = Path(tmp) / archive.name
        with staging.open('wb') as raw, gzip.GzipFile(filename='', fileobj=raw, mode='wb',
                                                       mtime=epoch, compresslevel=6) as compressed, \
                tarfile.open(mode='w|', fileobj=compressed) as bundle:
            checks = []

            def put(name, data, mode=0o644):
                info = tarfile.TarInfo(f'{base}/{name}')
                info.mode, info.size, info.mtime = mode, len(data), epoch
                bundle.addfile(info, io.BytesIO(data))
                checks.append(f'{hashlib.sha256(data).hexdigest()}  {name}\n')

            # Git supplies the file list and exact contents. Never traverse a
            # developer's home, build directory or untracked project files.
            with tarfile.open(fileobj=io.BytesIO(git('archive', commit))) as source:
                for entry in source:
                    if entry.isfile():
                        put(entry.name, source.extractfile(entry).read(),
                            0o755 if entry.mode & 0o111 else 0o644)
            put('bin/rivo', executable.read_bytes(), 0o755)
            put('build.json', (json.dumps(metadata, sort_keys=True, indent=2) + '\n').encode())
            put('SHA256SUMS', ''.join(checks).encode())
        staging.replace(archive)
        sums = Path(tmp) / (archive.name + '.sha256')
        sums.write_text(f'{checksum(archive)}  {archive.name}\n', encoding='utf-8')
        sums.replace(out / sums.name)
    print(archive)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, default=ROOT / 'dist', nargs='?')
    package(parser.parse_args().output.resolve())
