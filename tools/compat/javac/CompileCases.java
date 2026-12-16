// Test-only oracle. Compile each Java 8 source independently so a type error
// in one file cannot prevent flow analysis in another. No annotation processors.
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import javax.tools.Diagnostic;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaCompiler;
import javax.tools.JavaFileObject;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;

public final class CompileCases {
    public static void main(String[] args) throws Exception {
        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        List<String> flags = new java.util.ArrayList<String>(
            Arrays.asList("-proc:none", "-classpath", System.getProperty("java.class.path"), "-d", args[0])
        );
        if (!System.getProperty("java.specification.version").equals("1.8")) {
            flags.add("--release");
            flags.add("8");
        }
        try (StandardJavaFileManager files = compiler.getStandardFileManager(
                null, Locale.ROOT, StandardCharsets.UTF_8)) {
            for (int i = 1; i < args.length; i++) {
                File file = new File(args[i]);
                DiagnosticCollector<JavaFileObject> log = new DiagnosticCollector<>();
                boolean ok = compiler.getTask(null, files, log, flags, null,
                    files.getJavaFileObjects(file)).call();
                System.out.print(file.getName() + "\t" + (ok ? "ok" : "error"));
                for (Diagnostic<?> d : log.getDiagnostics()) {
                    if (d.getKind() == Diagnostic.Kind.ERROR) {
                        System.out.print("\t" + d.getLineNumber() + "," + d.getColumnNumber() + "," + d.getCode());
                    }
                }
                System.out.println();
            }
        }
    }
}
