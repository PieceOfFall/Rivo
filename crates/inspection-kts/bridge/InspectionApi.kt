@file:Suppress("unused")
package rivo.bridge

import com.intellij.openapi.util.Key
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiFile
import com.intellij.psi.util.PsiTreeUtil
import java.nio.file.Files
import java.nio.file.Path
import java.util.Base64

inline fun <reified T : PsiElement> PsiElement.descendantsOfType(): Collection<T> =
    PsiTreeUtil.findChildrenOfType(this, T::class.java)

inline fun <reified T : PsiElement> PsiElement.parentOfType(strict: Boolean = true): T? =
    PsiTreeUtil.getParentOfType(this, T::class.java, strict)

class LocalInspection(val visit: (PsiFile, Inspection) -> Unit)
class GlobalInspection(val visit: (Inspection) -> Unit)

private val locals = mutableListOf<LocalInspection>()
private val globals = mutableListOf<GlobalInspection>()
private val key = Key.create<Int>("rivo.input")

fun localInspection(action: (PsiFile, Inspection) -> Unit) =
    LocalInspection(action).also { locals.add(it) }

fun globalInspection(action: (Inspection) -> Unit) =
    GlobalInspection(action).also { globals.add(it) }

internal data class Input(val index: Int, val name: String, val target: Boolean)

class Inspection internal constructor(private val psi: PsiBridge, private val files: Map<String, Input>) {
    private val loaded = mutableMapOf<Int, java.lang.ref.WeakReference<PsiFile>>()

    internal fun parse(file: Input): PsiFile {
        loaded[file.index]?.get()?.let { return it }
        val source = Files.readString(Path.of("source-" + file.index))
        val parsed = psi.parse(file.name.substringAfterLast('/'), source)
        parsed.putUserData(key, file.index)
        loaded[file.index] = java.lang.ref.WeakReference(parsed)
        return parsed
    }

    fun findPsiFileByRelativeToProjectPath(path: String): PsiFile? =
        files[path.removePrefix("./")]?.let { parse(it) }

    fun registerProblem(element: PsiElement, message: String) {
        val index = element.containingFile?.getUserData(key)
            ?: error("The problem must refer to an input file")
        val range = element.textRange
        val encoded = Base64.getEncoder().encodeToString(message.toByteArray())
        println("@RIVO\t$index\t" + range.startOffset + "\t" + range.endOffset + "\t" + encoded)
    }
}

/** ABI entry point. Rust supplies the validated, staged source set. */
object RunInspection {
    @JvmStatic fun main(args: Array<String>) {
        val loader = Class.forName("RivoScript").getConstructor(Array<String>::class.java)
        loader.newInstance(emptyArray<String>() as Any)
        check(locals.isNotEmpty() || globals.isNotEmpty()) { "No inspections registered" }
        val rows = Files.readAllLines(Path.of("inputs")).mapIndexed { index, row ->
            val (group, target, name) = row.split('\t')
            group to Input(index, String(Base64.getDecoder().decode(name)), target == "1")
        }
        PsiBridge().use { psi ->
            for (entries in rows.groupBy({ it.first }, { it.second }).values) {
                val context = Inspection(psi, entries.associateBy { it.name })
                for (file in entries) if (file.target) {
                    val parsed = context.parse(file)
                    locals.forEach { it.visit(parsed, context) }
                }
                globals.forEach { it.visit(context) }
            }
        }
        println("@RIVO-DONE")
    }
}
