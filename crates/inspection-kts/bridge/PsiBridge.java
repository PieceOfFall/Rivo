package rivo.bridge;

import com.intellij.ide.highlighter.JavaFileType;
import com.intellij.openapi.Disposable;
import com.intellij.openapi.project.Project;
import com.intellij.openapi.util.Disposer;
import com.intellij.psi.PsiElement;
import com.intellij.psi.PsiFile;
import com.intellij.psi.PsiFileFactory;
import java.nio.file.Files;
import java.nio.file.Path;
import org.jetbrains.kotlin.cli.common.messages.MessageCollector;
import org.jetbrains.kotlin.cli.jvm.compiler.EnvironmentConfigFiles;
import org.jetbrains.kotlin.cli.jvm.compiler.KotlinCoreEnvironment;
import org.jetbrains.kotlin.config.CommonConfigurationKeys;
import org.jetbrains.kotlin.config.CompilerConfiguration;
import org.jetbrains.kotlin.psi.KtPsiFactory;

/** Small ABI boundary for the PSI objects bundled in the standalone Kotlin compiler. */
public final class PsiBridge implements AutoCloseable {
    private final Disposable lifetime = Disposer.newDisposable();
    private final Project project;

    public PsiBridge() {
        var configuration = new CompilerConfiguration();
        configuration.put(CommonConfigurationKeys.MODULE_NAME, "rivo");
        configuration.put(CommonConfigurationKeys.MESSAGE_COLLECTOR_KEY, MessageCollector.Companion.getNONE());
        org.jetbrains.kotlin.cli.FrontendConfigurationKeysKt.setExtensionsStorage(configuration,
            new org.jetbrains.kotlin.compiler.plugin.CompilerPluginRegistrar.ExtensionStorage());
        project = KotlinCoreEnvironment.createForProduction(lifetime, configuration,
            EnvironmentConfigFiles.JVM_CONFIG_FILES).getProject();
    }

    public PsiFile parse(String name, String source) {
        if (name.endsWith(".java")) {
            return PsiFileFactory.getInstance(project).createFileFromText(name, JavaFileType.INSTANCE, source);
        }
        return new KtPsiFactory(project, false).createFile(name, source);
    }

    private static void visit(PsiElement element, int depth) {
        if (depth > 384) throw new IllegalArgumentException("PSI tree too deep");
        System.out.println(depth + "\t" + element.getClass().getSimpleName());
        for (PsiElement child : element.getChildren()) visit(child, depth + 1);
    }

    public static void main(String[] args) throws Exception {
        try (var bridge = new PsiBridge()) {
            visit(bridge.parse(args[0], Files.readString(Path.of(args[0]))), 0);
        }
    }

    public void close() {
        Disposer.dispose(lifetime);
    }
}
