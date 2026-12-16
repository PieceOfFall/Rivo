import com.intellij.psi.PsiComment

val unfinishedComment = localInspection { file, inspection ->
    for (comment in file.descendantsOfType<PsiComment>()) {
        if (comment.text.contains("FIXME")) {
            inspection.registerProblem(comment, "Follow up before release")
        }
    }
}
