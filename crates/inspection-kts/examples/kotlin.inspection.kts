import org.jetbrains.kotlin.psi.KtNamedFunction

val htmlDescription = "Find Kotlin functions with placeholder names."
val placeholderFunction = localInspection { file, inspection ->
    for (function in file.descendantsOfType<KtNamedFunction>()) {
        if (function.name == "doStuff") {
            inspection.registerProblem(function.nameIdentifier ?: function, "Choose a specific function name")
        }
    }
}
