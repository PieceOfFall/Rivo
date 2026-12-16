"""Verify real method filters and fresh reports with Java 8 or Spring PetClinic."""
import argparse
import json
import subprocess
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

SERVICE = """package demo;
public class Prices {
    public static int price(){ return 7; }
    public static int discount(){ return 9; }
}
"""
TESTS = """package demo;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.assertEquals;
public class PricesTest {
    @Test void affected() {
        assertEquals("1.8", System.getProperty("java.specification.version"));
        assertEquals(7, Prices.price());
    }
    @Test void control() {
        assertEquals(0, Prices.discount());
    }
}
"""
POM = """<project><modelVersion>4.0.0</modelVersion>
<groupId>demo</groupId><artifactId>price</artifactId><version>1</version>
<properties><maven.compiler.source>1.8</maven.compiler.source>
<maven.compiler.target>1.8</maven.compiler.target></properties>
<dependencies><dependency><groupId>org.junit.jupiter</groupId>
<artifactId>junit-jupiter</artifactId><version>5.14.4</version><scope>test</scope>
</dependency></dependencies>
<build><plugins><plugin><artifactId>maven-surefire-plugin</artifactId>
<version>3.5.4</version></plugin></plugins></build></project>"""


def invoke(binary, root, name, **params):
    args = json.dumps(dict(**params, timeout=540_000))
    return json.loads(subprocess.check_output(
        [binary, '--root', root, '--profile', 'development', '--enhanced',
         'call', name, args], timeout=600))


def run(binary, root, symbol):
    return invoke(binary, root, 'run_affected_tests', symbolFqn=symbol)


def selected(binary, root, system, junit, validate):
    model = root / 'src/main/java/demo'
    test = root / 'src/test/java/demo'
    for path in (model, test):
        path.mkdir(parents=True)
    (model / 'Prices.java').write_text(SERVICE)
    (test / 'PricesTest.java').write_text(TESTS)
    if system == 'maven':
        (root / 'pom.xml').write_text(POM)
    else:
        (root / 'lib').mkdir()
        shutil.copyfile(junit, root / 'lib/platform.jar')
        if system == 'gradle':
            (root / 'settings.gradle').write_text("rootProject.name = 'prices'\n")
            (root / 'build.gradle').write_text(
                "plugins { id 'java' }\n"
                "dependencies { testImplementation files('lib/platform.jar') }\n"
                "test { useJUnitPlatform() }\n")
    if validate:
        all_steps = invoke(binary, root, 'validate_changes', symbolFqn='demo.Prices.price()',
                           build=True, runTests=True)
        assert all_steps['status'] == 'passed', all_steps
        assert all_steps['analysis']['checked'] == 1, all_steps
        assert all_steps['build']['status'] == 'passed', all_steps
        ok = all_steps['tests']
    else:
        ok = run(binary, root, 'demo.Prices.price()')
    assert ok['status'] == 'passed' and ok['executed'] == ok['passed'] == 1, ok
    assert ok['cases'][0]['selector'] == 'demo.PricesTest#affected', ok
    error = run(binary, root, "demo.Prices.discount()")
    assert error['status'] == 'failed' and error['executed'] == error['failed'] == 1, error
    assert error['cases'][0]['selector'] == 'demo.PricesTest#control', error
    assert error['cases'][0]['failureLine'] == 10, error
    print(system, "JDK 8: affected passed and control failed on line 10", flush=True)


def petclinic(binary, root, source):
    shutil.copytree(source, root, symlinks=True,
                    ignore=shutil.ignore_patterns('.git', 'mvnw', 'target', 'node_modules'))
    symbol = 'org.springframework.samples.petclinic.owner.Owner.getPet(Integer)'
    result = run(binary, root, symbol)
    assert result['status'] == 'passed' and result['executed'] == result['passed'] == 3, result
    actual = {c['selector'].split('#')[-1] for c in result['cases']}
    assert actual == {'shouldUpdatePetName', 'shouldAddNewVisitForPet', 'shouldFindVisitsByPetId'}
    print('PetClinic', result['passed'], 'passed', sorted(actual), flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--junit', type=Path, help='JUnit Console standalone 1.14.4')
    parser.add_argument('--systems', nargs='+', choices=['plain', 'maven', 'gradle'],
                        default=['plain', 'maven', 'gradle'])
    parser.add_argument('--petclinic', type=Path, help='Run PetClinic only, using its supported SDK')
    parser.add_argument('--validate', action='store_true', help='Check and build before running the selection')
    args = parser.parse_args()
    if not args.petclinic and not args.junit and set(args.systems) - {'maven'}:
        parser.error('--junit is required for plain and Gradle projects')
    exe = args.binary.resolve(strict=True)
    with TemporaryDirectory(prefix='rivo selective ') as tmp:
        if args.petclinic:
            petclinic(exe, Path(tmp, 'petclinic'), args.petclinic.resolve(strict=True))
        else:
            for name in args.systems:
                selected(exe, Path(tmp, name), name, args.junit, args.validate)
