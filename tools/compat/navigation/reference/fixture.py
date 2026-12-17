"""Construct disposable IDEA projects using only checked-in sources and a JDK 8."""

import shutil
import subprocess
from pathlib import Path
from xml.etree import ElementTree as xml
from zipfile import ZipFile, ZipInfo

SOURCES = Path(__file__).resolve().parents[4] / "tests/fixtures/navigation/reference"
RANKING = {
    "app.local": "project",
    "data.binary": "binary",
    "zipped.read": "mirror",
    "com.sun.example": "mirror",
    "sun.companion": "binary",
    "org.omg.demo": "binary",
    "org.omega": "project",
    "javafx.paint": "mirror",
}
ORIGINS = ("project", "binary", "mirror", "mismatch")


def save(element, path):
    path.parent.mkdir(exist_ok=True, parents=True)
    xml.indent(element)
    xml.ElementTree(element).write(path, encoding="utf-8")


def sdk(config, jdk):
    version = next(
        line.split('"')[1]
        for line in (jdk / "release").read_text().splitlines()
        if line.startswith("JAVA_VERSION=")
    )
    if not version.startswith("1.8.0_"):
        raise ValueError(f"This fixture requires JDK 8, found {version}")
    lib = jdk / "jre/lib"
    if not (lib / "rt.jar").is_file() or not (lib / "ext/nashorn.jar").is_file():
        raise ValueError("Expected rt.jar and ext/nashorn.jar from a full JDK 8")
    app = xml.Element("application")
    table = xml.SubElement(app, "component", name="ProjectJdkTable")
    entry = xml.SubElement(table, "jdk", version="2")
    for name, value in [
        ("name", "temurin8"),
        ("type", "JavaSDK"),
        ("version", f'java version "{version}"'),
        ("homePath", str(jdk)),
    ]:
        xml.SubElement(entry, name, value=value)
    roots = xml.SubElement(entry, "roots")
    for label, files in [
        ("annotationsPath", ["$APPLICATION_HOME_DIR$/plugins/java/lib/resources/jdkAnnotations.jar"]),
        ("classPath", sorted(lib.glob("*.jar")) + sorted((lib / "ext").glob("*.jar"))),
        ("sourcePath", [jdk / "src.zip"] if (jdk / "src.zip").is_file() else []),
    ]:
        root = xml.SubElement(xml.SubElement(roots, label), "root", type="composite")
        for item in files:
            xml.SubElement(root, "root", url=f"jar://{item}!/", type="simple")
    save(app, config / "options/jdk.table.xml")
    return version


def module(project):
    manager = xml.Element("project", version="4")
    component = xml.SubElement(
        manager,
        "component",
        name="ProjectRootManager",
        version="2",
        languageLevel="JDK_1_8",
        **{"project-jdk-name": "temurin8", "project-jdk-type": "JavaSDK"},
    )
    xml.SubElement(component, "output", url="file://$PROJECT_DIR$/out")
    save(manager, project / ".idea/misc.xml")
    model = xml.Element("project", version="4")
    modules = xml.SubElement(xml.SubElement(model, "component", name="ProjectModuleManager"), "modules")
    xml.SubElement(
        modules,
        "module",
        fileurl="file://$PROJECT_DIR$/sample.iml",
        filepath="$PROJECT_DIR$/sample.iml",
    )
    save(model, project / ".idea/modules.xml")
    iml = xml.Element("module", type="JAVA_MODULE", version="4")
    root = xml.SubElement(
        iml, "component", name="NewModuleRootManager", **{"inherit-compiler-output": "true"}
    )
    xml.SubElement(root, "exclude-output")
    content = xml.SubElement(root, "content", url="file://$MODULE_DIR$")
    xml.SubElement(content, "sourceFolder", url="file://$MODULE_DIR$/src", isTestSource="false")
    xml.SubElement(root, "orderEntry", type="inheritedJdk")
    xml.SubElement(root, "orderEntry", type="sourceFolder", forTests="false")
    return iml, root


def archive(project, root, src, classes, package, kind):
    entry = xml.SubElement(root, "orderEntry", type="module-library")
    library = xml.SubElement(entry, "library", name=package)
    path = Path(*package.split("."))
    for label, directory, suffix in [("CLASSES", classes, ""), ("SOURCES", src, "-sources")]:
        if suffix and kind == "binary":
            continue
        name = package + suffix + ".jar"
        files = sorted((directory / path).glob("*"))
        if not files:
            raise ValueError(f"Empty library {package} ({label})")
        with ZipFile(project / "lib" / name, "x") as jar:
            for item in files:
                jar.writestr(ZipInfo(item.relative_to(directory).as_posix()), item.read_bytes())
        xml.SubElement(xml.SubElement(library, label), "root", url=f"jar://$MODULE_DIR$/lib/{name}!/")


def build(work, project, jdk, origin):
    iml, root = module(project)
    source = project / "src"
    shutil.copytree(SOURCES, source)
    (project / "lib").mkdir()
    deps = work / "deps"
    classes = work / "classes"
    classes.mkdir()
    libraries = dict(RANKING)
    if origin != "project":
        deps.mkdir()
        shutil.move(source / "nesting", deps / "nesting")
        libraries["nesting"] = origin
    for package, kind in RANKING.items():
        folder = (source if kind == "project" else deps) / Path(*package.split("."))
        folder.mkdir(parents=True)
        (folder / "WeaveCandidate.java").write_text(
            f"""package {package};
public class WeaveCandidate {{
    public int weaveAnswer;
    public void weaveReceipt(int count) {{}}
    public static void weaveMarker() {{}}
}}
""",
            encoding="utf-8",
        )
    scores = source / "scores"
    scores.mkdir()
    methods = [
        f"    void {'x' * n}{end}() {{}}"
        for n in range(93, 102)
        for end in ("1B", "B", "_B", "1Bean", "_Bolt", "𐐨B")
    ]
    (scores / "Criteria.java").write_text(
        "package scores;\nclass Criteria {\n" + "\n".join(methods) + "\n}\n", encoding="utf-8"
    )
    # Compile the project for validity only. IDEA sees project sources and library JARs.
    sources = sorted(source.rglob("*.java")) + sorted(deps.rglob("*.java"))
    subprocess.run(
        [jdk / "bin/javac", "-g", "-encoding", "UTF-8", "-parameters", "-d", classes, *sources],
        check=True,
        timeout=60,
        env={"LANG": "C.UTF-8", "HOME": str(work)},
    )
    if origin == "mismatch":
        src = deps / "nesting/WidgetManager.java"
        src.write_text(
            src.read_text()
            .replace("startWidget(int", "startWidget(long")
            .replace("linkWorker", "unrelatedWorker"),
            encoding="utf-8",
        )
    for package, kind in libraries.items():
        if kind != "project":
            archive(project, root, deps, classes, package, kind)
    save(iml, project / "sample.iml")
