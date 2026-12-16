"""Compare PSI rendering, generated KTS help and in-project inspection scripts."""
from .plan import Plan

SCRIPT = """import com.intellij.psi.PsiMethod
val checkMethod = localInspection { file, inspection ->
    file.descendantsOfType<PsiMethod>().filter { it.name == "normalize" }.forEach {
        inspection.registerProblem(it.nameIdentifier ?: it, "Check normalization")
    }
}"""
FILE = 'src/sample/Greeting.java'


def extend(root):
    assert (root / FILE).is_file()


def cases(root):
    p = Plan()
    for language, code in [
            ('Java', 'class A {}'), ('Java', ''),
            ('Java', 'class Greeter { String id(String s) { return s; } }'),
            ('Java', 'class Bad { void m( }'),
            ('Java', 'interface F { default int f() { return 42; } }'),
            ('Java', 'class Test { Runnable r = () -> {}; }'),
            ('Kotlin', 'fun main() { println(1) }'),
            ('Kotlin', 'val n: Int? = null'), ('Rust', 'fn main() {}')]:
        p.add('generate_psi_tree', language=language, code=code)
    for language in ('Java', 'Kotlin', 'Rust'):
        p.add('generate_inspection_kts_api', language=language, wrapInTags=False)
        p.add('generate_inspection_kts_examples', language=language, includeAdditionalExamples=False)
    p.add('generate_inspection_kts_api', language='Java', wrapInTags=True)
    p.add('generate_inspection_kts_examples')
    p.add('compile_inspection_kts', inspectionKtsCode='val n = nonexistentFunction()')
    p.add('compile_inspection_kts', inspectionKtsCode=SCRIPT)
    p.add('run_inspection_kts', inspectionKtsCode=SCRIPT, contextPath=FILE)
    p.add('run_inspection_kts', inspectionKtsCode=SCRIPT, contextPath=FILE,
          targetFileContent='class Greeter { String name() { return "Ada"; } }')
    p.add('run_inspection_kts_examples', inspectionKtsCode=SCRIPT, examples=[
        dict(id='example', projectPath=str(root), targetFilePath=FILE)])
    p.add('run_inspection_kts_project', inspectionKtsCode=SCRIPT)
    return p
