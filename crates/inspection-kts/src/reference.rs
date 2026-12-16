//! Examples here are executable fixtures for the exposed Kotlin DSL.
const COMMON: &str = r#"
import com.intellij.psi.*
import com.intellij.psi.util.PsiTreeUtil

// Rivo supplies the following functions to inspection scripts.
fun localInspection(action: (PsiFile, Inspection) -> Unit): LocalInspection
fun globalInspection(action: (Inspection) -> Unit): GlobalInspection
inline fun <reified T : PsiElement> PsiElement.descendantsOfType(): Collection<T>
inline fun <reified T : PsiElement> PsiElement.parentOfType(strict: Boolean = true): T?
class Inspection {
    fun registerProblem(element: PsiElement, message: String)
    fun findPsiFileByRelativeToProjectPath(path: String): PsiFile?
}

// Source offsets use UTF-16. Report a nameIdentifier to highlight only a name.
// import com.intellij.psi.PsiElement
interface PsiElement {
    val text: String
    val parent: PsiElement?
    val children: Array<PsiElement>
    val containingFile: PsiFile
    val textRange: com.intellij.openapi.util.TextRange
}
interface PsiFile : PsiElement { val name: String }
interface PsiComment : PsiElement
"#;

const JAVA: &str = r#"
import com.intellij.psi.*

interface PsiJavaFile : PsiFile { val classes: Array<PsiClass> }
interface PsiClass : PsiElement {
    val qualifiedName: String?
    val methods: Array<PsiMethod>
    val fields: Array<PsiField>
}
interface PsiMethod : PsiElement {
    val name: String
    val nameIdentifier: PsiIdentifier?
    val body: PsiCodeBlock?
    val parameterList: PsiParameterList
    val returnType: PsiType?
}
interface PsiVariable : PsiElement { val type: PsiType }
interface PsiLocalVariable : PsiVariable
interface PsiMethodCallExpression : PsiElement {
    val argumentList: PsiExpressionList
    val methodExpression: PsiReferenceExpression
}
"#;
const KOTLIN: &str = r#"
import org.jetbrains.kotlin.psi.*

class KtFile : PsiFile
class KtNamedFunction : PsiElement {
    val name: String?
    val nameIdentifier: PsiElement?
    val valueParameters: List<KtParameter>
    val bodyExpression: KtExpression?
}
class KtClass : PsiElement
class KtProperty : PsiElement {
    val name: String?
    val isVar: Boolean
    val initializer: KtExpression?
}
class KtCallExpression : PsiElement {
    val calleeExpression: KtExpression?
    val valueArguments: List<KtValueArgument>
}
"#;

pub fn api(language: &str, wrap: bool) -> String {
    let language_api = match language.to_ascii_lowercase().as_str() {
        "java" => JAVA,
        "kotlin" => KOTLIN,
        _ => return format!("Error: Unsupported language '{language}'. Supported: Java, Kotlin"),
    };
    let text = format!("{}{language_api}", COMMON.trim_start());
    if wrap {
        format!("<API>\n<api.kt>\n{text}</api.kt>\n</API>")
    } else {
        text
    }
}

pub fn examples(language: &str, additional: bool) -> String {
    let mut sources = Vec::new();
    match language.to_ascii_lowercase().as_str() {
        "java" => sources.push(include_str!("../examples/java.inspection.kts")),
        "kotlin" => sources.push(include_str!("../examples/kotlin.inspection.kts")),
        "any" => sources.push(include_str!("../examples/comments.inspection.kts")),
        _ => {
            return format!(
                "Error: Unsupported language '{language}'. Supported: Java, Kotlin, Any"
            );
        }
    }
    if additional {
        if !language.eq_ignore_ascii_case("any") {
            sources.push(include_str!("../examples/comments.inspection.kts"));
        }
        sources.push(include_str!("../examples/global.inspection.kts"));
    }
    let mut text = String::from("<Examples>\n");
    for s in sources {
        text.push_str(&format!("<Example>\n{s}</Example>\n"));
    }
    text.push_str("</Examples>");
    text
}
