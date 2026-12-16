import com.intellij.psi.PsiMethod

val htmlDescription = "Report placeholder method names in Java sources."
val placeholderMethod = localInspection { file, inspection ->
    for (method in file.descendantsOfType<PsiMethod>()) {
        if (method.name == "doStuff") {
            inspection.registerProblem(method.nameIdentifier ?: method, "Choose a specific method name")
        }
    }
}
