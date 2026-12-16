"""Exercise a genuine, offline Gradle build with multiple Java 8 modules."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile

from tests.support.cli import development as call

MAIN = 'app/src/main/java/testapp/Main.java'


def put(root, path, text):
    target = root / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(text)
    return target


def fixture(root, work):
    # A tiny Maven repository with one transitive dependency and a conflict.
    versions = [
        ('api', '1', 'Api', 'public static String name(){return "api";}'),
        ('helper', '1', 'Helper', 'public static String version(){return "old";}'),
        ('helper', '2', 'Helper', 'public static String version(){return "new";}'),
        ('runtime', '1', 'Driver', ''),
        ('provided', '1', 'Provided', ''),
        ('test', '1', 'TestMarker', ''),
    ]
    java = Path(os.environ['JAVA_HOME'], 'bin', 'javac')
    version = subprocess.check_output([java, '-version'], text=True, stderr=subprocess.STDOUT)
    release = [] if '1.8.' in version else ['--release', '8']
    for name, version, cls, body in versions:
        source = put(work, cls + '.java', f'package demo; public class {cls} {{ {body} }}')
        subprocess.run([java, *release, '-proc:none', '-d', work, source], check=True, timeout=30)
        repo = root / 'repo' / 'example' / name / version
        deps = ('<dependencies><dependency><groupId>example</groupId><artifactId>helper</artifactId>'
                '<version>1</version></dependency></dependencies>' if name == 'api' else '')
        put(repo, f'{name}-{version}.pom',
            '<project><modelVersion>4.0.0</modelVersion><groupId>example</groupId>'
            f'<artifactId>{name}</artifactId><version>{version}</version>{deps}</project>')
        with zipfile.ZipFile(repo / f'{name}-{version}.jar', 'w') as archive:
            archive.write(work / 'demo' / (cls + '.class'), 'demo/' + cls + '.class')
        if cls == 'Api':
            with zipfile.ZipFile(repo / f'{name}-{version}-sources.jar', 'w') as archive:
                archive.write(source, 'demo/Api.java')

    put(root, 'settings.gradle', """rootProject.name = 'example'
include 'app', 'domain', 'other'
project(':domain').projectDir = file('components/library')
""")
    put(root, 'gradle.properties', 'compat=1.8\n')
    put(root, 'build.gradle', """subprojects {
    apply plugin: 'java-library'
    repositories { maven { url = rootProject.file('repo') } }
    java { sourceCompatibility = JavaVersion.toVersion(project.property('compat'))
           targetCompatibility = JavaVersion.toVersion(project.property('compat')) }
}
""")
    put(root, 'components/library/build.gradle', "dependencies { api 'example:api:1' }\n")
    put(root, 'components/library/src/main/java/model/Model.java',
        'package model; public class Model { public static String name() { return demo.Api.name(); } }')
    put(root, 'other/src/main/java/other/Invisible.java', 'package other; public class Invisible {}')
    put(root, 'app/build.gradle', """dependencies {
    implementation project(':domain')
    implementation 'example:helper:2'
    compileOnly 'example:provided:1'
    runtimeOnly 'example:runtime:1'
    testImplementation 'example:test:1'
}
""")
    put(root, 'app/src/main/resources/probe.txt', 'ready')
    put(root, MAIN, """package testapp;
public class Main {
    demo.Provided compileOnly;
    public static void main(String[] args) throws Exception {
        Class.forName("demo.Driver");
        for (String name : new String[]{"demo.Provided","demo.TestMarker","other.Invisible"}) {
            try { Class.forName(name); throw new AssertionError(name); }
            catch (ClassNotFoundException expected) {}
        }
        if (Main.class.getResource("/probe.txt") == null) throw new AssertionError("missing resources");
        System.out.println(System.getProperty("java.specification.version") + ":" +
            model.Model.name() + ":" + demo.Helper.version());
    }
}
""")
    put(root, 'app/src/test/java/testapp/Verify.java',
        'package testapp; class Verify { demo.TestMarker marker; }')


def kotlin_dsl(root):
    put(root, 'gradle/libs.versions.toml', """[libraries]
helper = { module = "example:helper", version = "2" }
""")
    (root / 'app/build.gradle').rename(root / 'app/unused.txt')
    put(root, 'app/build.gradle.kts', """plugins { `java-library` }
dependencies {
    implementation(project(":domain"))
    implementation(libs.helper)
    compileOnly("example:provided:1")
    runtimeOnly("example:runtime:1")
    testImplementation("example:test:1")
}
""")


def exercise(binary, root, launch_only, kts=False):
    def invoke(name, **params):
        return call(binary, root, name, params)

    def dependencies(scope):
        return invoke('analyze_dependencies', module='app', classpath=scope)

    if not launch_only:
        assert dependencies('compile')['resolution'] == 'gradle-declarative'
        put(root, '.gitignore', "gradle.properties\n*.local.gradle\n")
        put(root, 'app/user.local.gradle', '// Untracked local build conventions\n')
        report = invoke('sync_gradle_project', offline=True, timeout=150000)
        assert report['ok'] and report['offline'], report
        app = next(m for m in report['modules'] if m['name'] == 'app')
        assert app['javaVersion'] == 8, app
        assert not list(root.glob('**/build/classes/**/*.class'))
        for scope, expected in [
            ('compile', {'api', 'helper', 'provided'}), ('runtime', {'api', 'helper', 'runtime'}),
            ('testCompile', {'api', 'helper', 'test'}),
            ('test', {'api', 'helper', 'runtime', 'test'})
        ]:
            result = dependencies(scope)
            assert result['resolution'] == 'gradle-resolved', result
            graph = result['libraries']
            assert not graph['incomplete'], graph
            actual = {i['name']: i['version'] for i in graph['items']}
            assert actual == {'example:' + key: '2' if key == 'helper' else '1'
                              for key in expected}, graph
            assert str(root) not in json.dumps(graph)
            print(scope, actual, flush=True)
        hits = invoke('search_symbol', q='demo.Driver', include_external=True)
        assert any('runtime-1.jar!/demo/Driver.class' in h['filePath'] for h in hits['items']), hits
        sources = invoke('search_symbol', q='demo.Api.name', include_external=True)
        assert any('api-1-sources.jar!/demo/Api.java' in h['filePath'] for h in sources['items']), sources
        print("Runtime JAR and source attachment located", flush=True)
        build = invoke('build_project', filesToRebuild=[MAIN], timeout=120000)
        assert build['isSuccess'], build
        test_build = invoke('build_project', filesToRebuild=[
            'app/src/test/java/testapp/Verify.java', MAIN, 'components/library/src/main/java/model/Model.java'
        ], timeout=120000)
        assert test_build['isSuccess'], test_build
        bad = put(root, 'app/src/main/java/testapp/Bad.java',
                  'package testapp; class Bad { demo.Driver forbidden; }')
        failed = invoke('build_project', filesToRebuild=[str(bad.relative_to(root))], timeout=120000)
        assert not failed['isSuccess'], failed
        bad.write_text('package testapp; class Bad { Object value = java.util.List.of(1); }')
        checked = invoke('get_file_problems', filePath=str(bad.relative_to(root)))
        assert any('requires Java' in error['description'] for error in checked['errors']), checked
        api = invoke('build_project', filesToRebuild=[str(bad.relative_to(root))], timeout=120000)
        assert not api['isSuccess'], ("Java 9 API accepted in a Java 8 subproject", api)
        bad.write_text('package testapp; class Bad {}')
        print("Selected compilation excludes runtimeOnly", flush=True)

    points = invoke('get_run_configurations', filePath=MAIN)['runPoints']
    result = invoke('execute_run_configuration', filePath=MAIN, line=points[0]['line'], timeout=150000)
    assert result['exitCode'] == 0 and result['output'].strip().endswith(':api:new'), result
    main_class = root / 'app/build/classes/java/main/testapp/Main.class'
    assert main_class.read_bytes()[6:8] == bytes([0, 52])
    assert not (root / 'other/build/classes/java/main/other/Invisible.class').exists()
    print('Gradle launch', result['output'].strip(), 'major 52', flush=True)
    if not launch_only:
        extra = put(root, 'other/build.gradle', "dependencies { runtimeOnly 'example:runtime:1' }")
        assert dependencies('compile')['resolution'] == 'gradle-declarative'
        extra.rename(root / 'other/unused.txt')
        assert dependencies('compile')['resolution'] == 'gradle-resolved'
        ignored = root / 'app/user.local.gradle'
        old = ignored.read_text()
        ignored.write_text('// new convention')
        assert dependencies('compile')['resolution'] == 'gradle-declarative'
        ignored.write_text(old)
        assert dependencies('compile')['resolution'] == 'gradle-resolved'
        file = root / ('gradle/libs.versions.toml' if kts else 'app/build.gradle')
        previous, following = ('"2"', '"1"') if kts else ('helper:2', 'helper:1')
        saved = file.stat()
        file.write_text(file.read_text().replace(previous, following))
        os.utime(file, ns=(saved.st_atime_ns, saved.st_mtime_ns))
        assert dependencies('compile')['resolution'] == 'gradle-declarative'
        file.write_text(file.read_text().replace(following, previous))
        assert dependencies('compile')['resolution'] == 'gradle-resolved'
        pom = root / 'repo/example/api/1/api-1.pom'
        old = pom.read_text()
        pom.write_text(old.replace('helper', 'provided'))
        assert dependencies('compile')['resolution'] == 'gradle-declarative'
        pom.write_text(old)
        assert dependencies('compile')['resolution'] == 'gradle-resolved'
        jar = root / 'repo/example/helper/2/helper-2.jar'
        old = jar.stat()
        replacement = jar.with_suffix('.tmp')
        replacement.write_bytes(jar.read_bytes())
        os.utime(replacement, ns=(old.st_atime_ns, old.st_mtime_ns))
        replacement.replace(jar)
        assert dependencies('compile')['resolution'] == 'gradle-declarative'
        print('New, ignored and same-mtime inputs and a replaced JAR invalidated the model', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--launch-only', action='store_true')
    parser.add_argument('--kts', action='store_true')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rivo-gradle-") as tmp:
        project = Path(tmp, 'multi module')
        fixture(project, Path(tmp))
        if args.kts:
            kotlin_dsl(project)
        exercise(args.binary.resolve(strict=True), project, args.launch_only, args.kts)
