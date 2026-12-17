@file:Suppress("unused")
package rivo.bridge

import com.intellij.psi.PsiElement
import com.intellij.psi.PsiFile
import com.intellij.psi.util.PsiTreeUtil

// Compile-time types for inspection.kts. Only the Kotlin compiler can
// substitute a script's reified type argument in these two inline calls.
inline fun <reified T : PsiElement> PsiElement.descendantsOfType(): Collection<T> =
    PsiTreeUtil.findChildrenOfType(this, T::class.java)

inline fun <reified T : PsiElement> PsiElement.parentOfType(strict: Boolean = true): T? =
    PsiTreeUtil.getParentOfType(this, T::class.java, strict)

class LocalInspection(val visit: (PsiFile, Inspection) -> Unit)
class GlobalInspection(val visit: (Inspection) -> Unit)

external fun localInspection(action: (PsiFile, Inspection) -> Unit): LocalInspection
external fun globalInspection(action: (Inspection) -> Unit): GlobalInspection

class Inspection internal constructor(@JvmField internal val group: Int) {
    external fun findPsiFileByRelativeToProjectPath(path: String): PsiFile?
    external fun registerProblem(element: PsiElement, message: String)
}
