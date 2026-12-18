"""Package the checked-in project and a locally built release executable.

Supports Linux (x86_64, arm64), macOS (arm64, x86_64), and Windows (x86_64,
arm64). Produces deterministic .tar.gz archives on Unix and .zip archives on
Windows. Does not sign, upload, or publish files.
"""
import argparse
from datetime import datetime, timezone
import gzip
import hashlib
import io
import json
from pathlib import Path
import platform
import subprocess
import tarfile
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[2]

PLATFORMS = {
    ('Linux', 'x86_64'): ('linux-x86_64', 'tar.gz', 'rivo'),
    ('Linux', 'aarch64'): ('linux-arm64', 'tar.gz', 'rivo'),
    ('Linux', 'arm64'): ('linux-arm64', 'tar.gz', 'rivo'),
    ('Darwin', 'arm64'): ('macos-arm64', 'tar.gz', 'rivo'),
    ('Darwin', 'x86_64'): ('macos-x86_64', 'tar.gz', 'rivo'),
    ('Windows', 'AMD64'): ('windows-x86_64', 'zip', 'rivo.exe'),
    ('Windows', 'x86_64'): ('windows-x86_64', 'zip', 'rivo.exe'),
    ('Windows', 'ARM64'): ('windows-arm64', 'zip', 'rivo.exe'),
}


def host_spec():
    key = (platform.system(), platform.machine())
    spec = PLATFORMS.get(key)
    if spec is None:
        raise SystemExit(f'Unsupported host platform: {key[0]} {key[1]}')
    return spec


def git(*args):
    return subprocess.check_output(['git', *args], cwd=ROOT)


def checksum(path):
    digest = hashlib.sha256()
    with path.open('rb') as content:
        for chunk in iter(lambda: content.read(1 << 20), b''):
            digest.update(chunk)
    return digest.hexdigest()


def _zip_timestamp(epoch):
    dt = datetime.fromtimestamp(max(epoch, 315532800), tz=timezone.utc)
    return (dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second)


def _write_tar_gz(staging, base, epoch, entries):
    checks = []
    with staging.open('wb') as raw, gzip.GzipFile(
        filename='', fileobj=raw, mode='wb', mtime=epoch, compresslevel=6
    ) as compressed, tarfile.open(mode='w|', fileobj=compressed) as bundle:
        def put(name, data, mode=0o644):
            info = tarfile.TarInfo(f'{base}/{name}')
            info.mode, info.size, info.mtime = mode, len(data), epoch
            bundle.addfile(info, io.BytesIO(data))
            checks.append(f'{hashlib.sha256(data).hexdigest()}  {name}\n')

        for name, data, mode in entries:
            put(name, data, mode)
        put('SHA256SUMS', ''.join(checks).encode())


def _write_zip(staging, base, epoch, entries):
    stamp = _zip_timestamp(epoch)
    checks = []
    with zipfile.ZipFile(staging, 'w', compression=zipfile.ZIP_DEFLATED, compresslevel=6) as bundle:
        def put(name, data, mode=0o644):
            info = zipfile.ZipInfo(f'{base}/{name}', date_time=stamp)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = (0o100000 | mode) << 16
            bundle.writestr(info, data)
            checks.append(f'{hashlib.sha256(data).hexdigest()}  {name}\n')

        for name, data, mode in entries:
            put(name, data, mode)
        put('SHA256SUMS', ''.join(checks).encode())


def package(out, expected_platform=None, expected_os=None, allow_dirty=False):
    if expected_os and platform.system() != expected_os:
        raise SystemExit(f'Expected {expected_os}, got {platform.system()}')
    target_platform, fmt, exe_name = host_spec()
    if expected_platform and target_platform != expected_platform:
        raise SystemExit(f'Expected {expected_platform}, got {target_platform}')
    if not allow_dirty:
        dirty = git('status', '--porcelain', '--', 'Cargo.*', 'crates', 'src', 'build.rs', '.cargo')
        if dirty:
            raise SystemExit('Commit all changed build inputs before packaging')
    commit = git('rev-parse', 'HEAD').decode().strip()
    epoch = int(git('show', '-s', '--format=%ct', commit))
    build = subprocess.check_output(
        [
            'cargo',
            'build',
            '--release',
            '--locked',
            '--bin',
            'rivo',
            '--message-format=json-render-diagnostics',
        ],
        cwd=ROOT,
    )
    outputs = [json.loads(line) for line in build.splitlines() if line.strip()]
    executable, = [
        Path(o['executable'])
        for o in outputs
        if o.get('executable')
        and o['target']['name'] == 'rivo'
        and o['reason'] == 'compiler-artifact'
    ]
    version = subprocess.check_output([executable, '--version'], text=True).split()[1]
    base = f'rivo-{version}-{commit[:10]}-{target_platform}'
    out.mkdir(exist_ok=True, parents=True)
    archive = out / f'{base}.{fmt}'
    rel_exe = f'bin/{exe_name}'
    metadata = {
        'version': version,
        'revision': commit,
        'platform': target_platform,
        'executable': rel_exe,
        'sha256': checksum(executable),
    }
    entries = []
    # Git supplies the file list and exact contents. Never traverse a
    # developer's home, build directory or untracked project files.
    with tarfile.open(fileobj=io.BytesIO(git('archive', commit))) as source:
        for entry in source:
            if entry.isfile():
                entries.append(
                    (
                        entry.name,
                        source.extractfile(entry).read(),
                        0o755 if entry.mode & 0o111 else 0o644,
                    )
                )
    entries.append((rel_exe, executable.read_bytes(), 0o755))
    entries.append(
        ('build.json', (json.dumps(metadata, sort_keys=True, indent=2) + '\n').encode(), 0o644)
    )
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        staging = Path(tmp) / archive.name
        if fmt == 'tar.gz':
            _write_tar_gz(staging, base, epoch, entries)
        else:
            _write_zip(staging, base, epoch, entries)
        staging.replace(archive)
        sums = Path(tmp) / (archive.name + '.sha256')
        sums.write_text(f'{checksum(archive)}  {archive.name}\n', encoding='utf-8')
        sums.replace(out / sums.name)
    print(archive)
    return archive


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
