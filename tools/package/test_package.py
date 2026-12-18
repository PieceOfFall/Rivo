"""Build the local release bundle on any supported host, verify checksums, and smoke-test."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build as packager


ROOT = packager.ROOT


def digest(path):
    h = hashlib.sha256()
    with path.open('rb') as f:
        for chunk in iter(lambda: f.read(1 << 20), b''):
            h.update(chunk)
    return h.hexdigest()


def make(out, allow_dirty=False):
    cmd = [sys.executable, str(ROOT / 'tools/package/build.py'), str(out)]
    if allow_dirty:
        cmd.append('--allow-dirty')
    subprocess.run(cmd, check=True, cwd=ROOT)
    target_platform, fmt, _ = packager.host_spec()
    archive, = out.glob(f'rivo-*-{target_platform}.{fmt}')
    check = (archive.parent / (archive.name + '.sha256')).read_text(encoding='utf-8')
    assert check.strip() == f'{digest(archive)}  {archive.name}'
    return archive


def extract(archive, dest):
    if archive.name.endswith('.tar.gz'):
        with tarfile.open(archive) as data:
            names = [e.name for e in data if e.isfile()]
            assert len({name.split('/')[0] for name in names}) == 1
            assert all('/.git/' not in name and '/target/' not in name for name in names)
            if hasattr(tarfile, 'data_filter'):
                data.extractall(dest, filter='data')
            else:
                data.extractall(dest)
    else:
        with zipfile.ZipFile(archive) as data:
            names = [info.filename for info in data.infolist() if not info.is_dir()]
            assert len({name.split('/')[0] for name in names}) == 1
            assert all('/.git/' not in name and '/target/' not in name for name in names)
            data.extractall(dest)
    folder, = dest.iterdir()
    return folder


def verify(allow_dirty=False):
    target_platform, _, exe_name = packager.host_spec()
    with tempfile.TemporaryDirectory(prefix='rivo-bundle-') as d:
        tmp = Path(d)
        archive = make(tmp / 'build', allow_dirty=allow_dirty)
        assert digest(archive) == digest(make(tmp / 'repeated', allow_dirty=allow_dirty))
        folder = extract(archive, tmp / 'extracted')
        ready = folder / 'bin' / exe_name
        assert ready.is_file()
        if os.name != 'nt':
            assert os.access(ready, os.X_OK)
        meta = json.loads((folder / 'build.json').read_text(encoding='utf-8'))
        assert meta['platform'] == target_platform
        assert meta['executable'] == f'bin/{exe_name}'
        assert meta['sha256'] == digest(ready)
        assert (folder / 'README.md').exists() and (folder / 'docs/guides/java8.md').exists()
        for line in (folder / 'SHA256SUMS').read_text(encoding='utf-8').splitlines():
            expected, name = line.split('  ', 1)
            assert expected == digest(folder / name), name
        project = tmp / 'sample'
        project.mkdir()
        (project / 'Welcome.java').write_text(
            'public class Welcome { public int id; }', encoding='utf-8'
        )
        if os.name == 'nt':
            env = {
                'USERPROFILE': str(tmp),
                'LOCALAPPDATA': str(tmp / 'local'),
                'TEMP': str(tmp),
                'TMP': str(tmp),
                'RIVO_CACHE_DIR': str(tmp / 'cache'),
                'PATH': os.environ.get('SystemRoot', r'C:\Windows') + r'\System32',
            }
        else:
            env = {
                'HOME': str(tmp),
                'TMPDIR': str(tmp),
                'RIVO_CACHE_DIR': str(tmp / 'cache'),
                'PATH': '/usr/bin:/bin',
            }

        def run(*args):
            return json.loads(
                subprocess.check_output(
                    [str(ready), '--root', str(project), *args],
                    cwd=tmp,
                    env=env,
                    timeout=30,
                )
            )

        strict = run('--profile', 'autonomous', 'tools')
        tools = {v['name'] for v in strict}
        assert len(tools) == 89 and 'open_file_in_editor' not in tools
        assert 'trace_spring_advice' not in tools
        extra = run('--enhanced', '--profile', 'autonomous', 'tools')
        assert 'trace_spring_advice' in {v['name'] for v in extra}
        src = subprocess.check_output(
            [
                str(ready),
                '--root',
                str(project),
                'call',
                'read_file',
                '{"file_path":"Welcome.java","offset":1}',
            ],
            cwd=tmp,
            env=env,
            timeout=30,
        )
        assert b'public int id' in src
        cfg = run('--enhanced', 'call', 'trace_spring_config')
        assert cfg['total'] == 0 and not cfg['warnings']
        doc = run('doctor')
        assert doc['nativeAnalysis'] is True and doc['executedPrograms'] is False
        # Without JAVA_HOME in isolated PATH=/usr/bin:/bin, macOS /usr/bin/javac stub
        # must not be misidentified as a valid JDK.
        assert doc['projectJdk']['status'] == 'missing', doc
        print(
            f'reproducible {target_platform} archive, checksums verified,',
            len(tools),
            'strict,',
            len(extra),
            'enhanced tools, isolated home and startup verified',
        )


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        '--allow-dirty',
        action='store_true',
        help='allow uncommitted build inputs for local smoke verification',
    )
    verify(allow_dirty=parser.parse_args().allow_dirty)
