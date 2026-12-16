"""Create a fresh, self-contained Java 8 project for local MCP comparisons."""
import argparse
from pathlib import Path
import subprocess
from xml.sax.saxutils import quoteattr

import inspections
import calls
import navigation
import workflows

API = """package sample;

/** Formats display names. */
public interface Formatter {
    /** Format a word.
     * @param name input word
     * @return the visible name
     */
    String format(String name);
}
"""

MAIN = """package sample;

import java.util.Locale;

public class Greeting implements Formatter {
    private static final String PREFIX = "Hello, ";

    /** Format a name. */
    @Override
    public String format(String name) {
        return PREFIX + normalize(name);
    }

    public String format(int number) {
        return format(String.valueOf(number));
    }

    private String normalize(String value) {
        return value.trim().toUpperCase(Locale.ROOT);
    }

    public static void main(String[] args) {
        Greeting app = new Greeting();
        System.out.println(app.format("Ada"));
        System.out.println(app.format(42));
    }
}
"""

USE = """package sample;

public class Caller {
    public String run(Formatter formatter) {
        return formatter.format("Ada") + formatter.format("Lin");
    }
}
"""


def create(root, sdk='temurin8'):
    root.mkdir(parents=True, exist_ok=False)
    src = root / 'src/sample'
    src.mkdir(parents=True)
    for name, data in [('Formatter', API), ('Greeting', MAIN), ('Caller', USE)]:
        (src / (name + '.java')).write_text(data, encoding='utf-8')
    res = root / 'resources'
    res.mkdir()
    (res / 'message.txt').write_text('First line\nHello, Ada\n你好 🌏\n\nHello, Lin\nend\n',
                                     encoding='utf-8')
    (res / 'sample.csv').write_text('id,name\n1,Ada\n2,小明\n', encoding='utf-8')
    (root / 'sample.iml').write_text("""<module type="JAVA_MODULE" version="4">
 <component name="NewModuleRootManager" inherit-compiler-output="true">
  <exclude-output/>
  <content url="file://$MODULE_DIR$">
   <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/>
   <sourceFolder url="file://$MODULE_DIR$/resources" type="java-resource"/>
  </content>
  <orderEntry type="inheritedJdk"/>
  <orderEntry type="sourceFolder" forTests="false"/>
 </component>
</module>""")
    idea = root / '.idea'
    idea.mkdir()
    (idea / 'modules.xml').write_text("""<project version="4">
 <component name="ProjectModuleManager">
  <modules><module fileurl="file://$PROJECT_DIR$/sample.iml" filepath="$PROJECT_DIR$/sample.iml"/></modules>
 </component>
</project>""")
    (idea / 'misc.xml').write_text(f"""<project version="4">
 <component name="ProjectRootManager" version="2" languageLevel="JDK_1_8"
   project-jdk-name={quoteattr(sdk)} project-jdk-type="JavaSDK">
  <output url="file://$PROJECT_DIR$/out"/>
 </component>
</project>""")
    (idea / 'vcs.xml').write_text("""<project version="4">
 <component name="VcsDirectoryMappings"><mapping directory="$PROJECT_DIR$" vcs="Git"/></component>
</project>""")
    run = root / '.run'
    run.mkdir()
    (run / 'Greeting.run.xml').write_text("""<component name="ProjectRunConfigurationManager">
 <configuration default="false" name="Greeting" type="Application" factoryName="Application">
  <option name="MAIN_CLASS_NAME" value="sample.Greeting"/>
  <module name="sample"/>
  <method v="2"><option name="Make" enabled="true"/></method>
 </configuration>
</component>""")
    (root / '.gitignore').write_text('.idea/\nout/\n')
    subprocess.run(['git', 'init', '-q', '-b', 'main'], cwd=root, check=True)
    subprocess.run(['git', 'add', 'src', 'resources', '.gitignore', '.run', 'sample.iml'],
                   cwd=root, check=True)
    subprocess.run(['git', '-c', 'user.name=Rivo Test', '-c', 'user.email=rivo@localhost',
                    '-c', 'commit.gpgsign=false', 'commit', '-qm', 'Sample Java 8 project'],
                   cwd=root, check=True)
    (root / 'notes.txt').write_text('extra file\n', encoding='utf-8')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--sdk', default='temurin8')
    suites = parser.add_mutually_exclusive_group()
    workflows.options(suites)
    calls.options(suites)
    navigation.options(suites)
    suites.add_argument('--jar', action='store_true', help='Add Java 8 binary-only dependency samples')
    suites.add_argument('--exceptions', action='store_true', help='Add Java 8 exception samples')
    inspections.options(suites)
    suites.add_argument('--types', action='store_true', help='Add Java 8 type and scope diagnostics')
    suites.add_argument('--diagnostics', action='store_true', help='Add Java 8 control-flow samples')
    suites.add_argument('--directories', action='store_true', help='Add filename ordering fixtures')
    suites.add_argument('--ranking', action='store_true', help='Add Java symbol ranking fixtures')
    suites.add_argument('--names', action='store_true', help='Add Java symbol search fixtures')
    suites.add_argument('--execution', action='store_true', help='Add the disposable runtime fixtures')
    suites.add_argument('--debug', action='store_true', help='Add the disposable debugger fixtures')
    parser.add_argument('--classpath', help='Local JARs for --assertion-libraries, in Java classpath syntax')
    parser.add_argument('--kotlin-stdlib', type=Path,
                        help='Local kotlin-stdlib.jar for Java to Kotlin workflows')
    options = parser.parse_args()
    if bool(options.kotlin_stdlib) != (options.workflow in workflows.KOTLIN_WORKFLOWS):
        parser.error('Use --kotlin-stdlib with --workflow conversion or migration')
    if bool(options.classpath) != (options.inspection is inspections.library_assertions):
        parser.error('Use --classpath and --assertion-libraries together')
    create(options.root, options.sdk)
    if options.workflow:
        workflows.SUITES[options.workflow].extend(options.root)
        if options.kotlin_stdlib:
            workflows.conversion.attach_runtime(options.root, options.kotlin_stdlib)
    if options.hierarchy:
        options.hierarchy.extend(options.root)
    if options.navigation:
        options.navigation.extend(options.root)
    if options.jar:
        import binary_cases
        import diagnostic_cases
        binary_cases.attach(options.root)
        diagnostic_cases.extend(options.root, binary_cases)
    if options.exceptions:
        import diagnostic_cases
        import exception_cases
        diagnostic_cases.extend(options.root, exception_cases)
    if options.inspection is inspections.library_assertions:
        options.inspection.extend(options.root, options.classpath)
    elif options.inspection:
        options.inspection.extend(options.root)
    if options.types:
        import diagnostic_cases
        import type_cases
        diagnostic_cases.extend(options.root, type_cases)
    if options.diagnostics:
        from diagnostic_cases import extend
        extend(options.root)
    if options.directories:
        from directory_cases import extend
        extend(options.root)
    if options.ranking:
        from rank_cases import extend
        extend(options.root)
    if options.names:
        from symbol_cases import extend
        extend(options.root)
    if options.execution:
        from launch_cases import extend
        extend(options.root)
    if options.debug:
        from debug_cases import extend
        extend(options.root)
