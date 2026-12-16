"""Build the local release bundle, verify content, then run it outside this checkout."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile


ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def make(out):
    subprocess.run([sys.executable, ROOT / 'tools/package/linux.py', out], check=True, cwd=ROOT)
    archive, = out.glob('rivo-*-linux-x86_64.tar.gz')
    check = (archive.parent / (archive.name + '.sha256')).read_text()
    assert check.strip() == f'{digest(archive)}  {archive.name}'
    return archive


def verify():
    with tempfile.TemporaryDirectory(prefix='rivo-bundle-') as d:
        tmp = Path(d)
        archive = make(tmp / 'build')
        assert digest(archive) == digest(make(tmp / 'repeated'))
        with tarfile.open(archive) as data:
            names = [e.name for e in data if e.isfile()]
            assert len({name.split('/')[0] for name in names}) == 1
            assert all('/.git/' not in name and '/target/' not in name for name in names)
            data.extractall(tmp / 'extracted', filter='data')
        folder, = (tmp / 'extracted').iterdir()
        ready = folder / 'bin/rivo'
        assert ready.is_file() and os.access(ready, os.X_OK)
        assert (folder / 'README.md').exists() and (folder / 'docs/guides/java8.md').exists()
        for line in (folder / 'SHA256SUMS').read_text().splitlines():
            expected, name = line.split('  ', 1)
            assert expected == digest(folder / name), name
        project = tmp / 'sample'
        project.mkdir()
        (project / 'Welcome.java').write_text('public class Welcome { public int id; }')
        env = {'HOME': str(tmp), 'TMPDIR': str(tmp), 'RIVO_CACHE_DIR': str(tmp / 'cache'),
               'PATH': '/usr/bin:/bin'}

        def run(*args):
            return json.loads(subprocess.check_output([ready, '--root', project, *args], cwd=tmp,
                                                     env=env, timeout=30))

        strict = run('--profile', 'autonomous', 'tools')
        tools = {v['name'] for v in strict}
        assert len(tools) == 89 and 'open_file_in_editor' not in tools
        assert 'trace_spring_advice' not in tools
        extra = run('--enhanced', '--profile', 'autonomous', 'tools')
        assert 'trace_spring_advice' in {v['name'] for v in extra}
        src = subprocess.check_output([ready, '--root', project, 'call', 'read_file',
                                       '{"file_path":"Welcome.java","offset":1}'],
                                      cwd=tmp, env=env, timeout=30)
        assert b'public int id' in src
        cfg = run('--enhanced', 'call', 'trace_spring_config')
        assert cfg['total'] == 0 and not cfg['warnings']
        print('reproducible archive, checksums verified,', len(tools), 'strict,',
              len(extra), 'enhanced tools, isolated home and startup verified')


if __name__ == '__main__':
    verify()
