import com.intellij.psi.PsiMethod

val apiEntryPoint = globalInspection { inspection ->
    val api = inspection.findPsiFileByRelativeToProjectPath("src/main/java/Api.java")
    api?.descendantsOfType<PsiMethod>()?.filter { it.name == "debug" }?.forEach {
        inspection.registerProblem(it, "Keep debug helpers out of the public API")
    }
}
