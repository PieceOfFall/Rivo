"""Build a temporary library of Java 8 declarations without an adjacent source tree."""
from pathlib import Path
import os
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile


def attach(root, sources, java_home=None):
    compiler = Path(java_home or os.environ['JAVA_HOME'], 'bin', 'javac')
    version = subprocess.check_output([compiler, '-version'], stderr=subprocess.STDOUT, text=True, timeout=15)
    flags = [] if '1.8.' in version else ['--release', '8']
    dest = root / 'lib/annotated.jar'
    dest.parent.mkdir(exist_ok=True)
    with TemporaryDirectory() as tmp:
        subprocess.run([compiler, *flags, '-encoding', 'UTF-8', '-proc:none', '-parameters',
                        '-d', tmp, *sources], check=True, timeout=60)
        with ZipFile(dest, 'x') as jar:
            for file in sorted(Path(tmp).rglob('*.class')):
                data = file.read_bytes()
                if data[:8] != bytes.fromhex('cafebabe00000034'):
                    raise ValueError(f'Expected a Java 8 class: {file}')
                jar.writestr(file.relative_to(tmp).as_posix(), data)
    iml = root / 'sample.iml'
    entry = """  <orderEntry type="module-library">
   <library name="annotated"><CLASSES>
    <root url="jar://$MODULE_DIR$/lib/annotated.jar!/"/>
   </CLASSES></library>
  </orderEntry>
"""
    iml.write_text(iml.read_text().replace(" </component>", entry + " </component>"))
    return dest
