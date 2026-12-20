# JavadocHtmlLint 的完整外部调用边界

IU-263.8311.190。沿[外部检查](external-execution.md)核对 JavadocHtmlLintAnnotator 的非桥接实现、重载与 lambda。偏移均相对于各自方法。未启动 JVM 诊断程序或做样本验证。

## 前置条件与输入

* Inspections.xml 的 JavadocHtmlLintInspection 默认关闭，级别 ERROR。它是 LocalInspectionTool，同时实现 ExternalAnnotatorBatchInspection，getInspectionForBatchShortName 取短名，带 GlobalInspectionContext 的 checkFile 遍历 PSI 根并在配对名相等时交给 ExternalAnnotatorInspectionVisitor。主 pass 的 ExternalToolPass 直接用注解器，是否为 MCP lint_files 不决定调用上述批处理重载。
* getPairedBatchInspectionShortName 返回 JavadocHtmlLint。启用后 collectInformation 进读动作，isJava8SourceFile 在 1、20、28、38 和 67 检查文件有效、类型为 PsiJavaFile、语言级别至少 JDK_1_8、有虚拟文件且 ProjectFileIndex.isInSourceContent 为真。lambda 在 33 还要求文件文本含字面序列 `/**`。不预先检查这个序列属于哪个 token。Info 只存文件。
* doAnnotate 重新进读动作，仅在文件仍有效时取文本。文本或虚拟文件缺失返回 null。48、60 以虚拟文件字符集编码，69 调 createTempFile，在 PathManager.getTempPath() 下创建 javadocHtmlLint 前缀的 .java 并写字节。该调用在命令执行的 try 之前。随后 94 组命令，101 调 ExecUtil.execAndGetOutput，108 查退出码。命令部分捕获 Exception 记 debug 并返回 null。正常、异常出口在 161、217、258、269 都有 FileUtil.delete 调用。

## 谁决定运行时

findJdk 的 lambda 用 ProjectRootManager.fileIndex.getModuleForFile。30 先取模块 SDK，52 再试项目 SDK。两者均以 isJdk8 要求对象非空、版本判定通过并有可用 JRE 路径。76 最后取 JavaAwareProjectJdkTableImpl.getInternalJdk。缓存首次创建以 java.home 为根，当它只有 JRE 且父目录同时是 JRE 和 JDK 时取父目录。以当前 Java 版本拼名字，传绝对路径和是否仅 JRE 建 SDK。移除内部 SDK 会清掉引用。

* JdkUtil.checkForJre(String) 用 Path.of 转路径。checkForJdkOrJre 检查 bin 下指定文件是否存在。CheckFor.JRE 是 java，JDK 是 javac。JavaNameKt 按路径的 EelOsFamily 区分 Posix 原名与 Windows 的 .exe。checkForJdk 还要求模块运行时、jre/lib/rt.jar、classes 目录、jre/lib/vm.jar 或 ../Classes/classes.jar 之一。模块运行时看普通文件 lib/jrt-fs.jar 或目录 modules/java.base。
* JavaSdkUtil.isJdkAtLeast 走 JavaSdkVersionUtil 而非 JavaSdkImpl.isOfVersionOrHigher。前者读取 SDK 类型，非 JavaSdk 的 SdkType 还会转 dependencyType。最终不能得到 JavaSdk 或版本未知时 actual 为 null，**isAtLeast 仍返回 true**。已知版本用枚举顺序比较。JavaSdkImpl 按 SDK 版本字符串 computeIfAbsent 调 JavaVersion.tryParse，再按 feature 下标取 JavaSdkVersion，枚举到 JDK_28，超出返回 null。未知放行只说明这个比较的结果，不能保证命令能运行。

### JavaVersion.Companion.parse

去掉两端小于等于空格的字符。依序检查 Runtime Environment、OpenJ9、GraalVM。相应定位串为 `(build `、`version `、`Java `，在当前串的正索引出现才从该处截取。347 以 Character.isDigit 交替切分非数字段与数字段，从非数字段开始，允许首段为空。444 读首个十进制整数。minor、update、build 初值 0，ea 初值 false。

1. 直接格式接受 5 到 49。自分隔符下标 1 跳过连续的单点，至少跳过一个且有第三段数字时，552、568 才一起读取第二、第三段作 minor 与 update。遇以短横开头的下一段，636、647 判断 -ea 或 -internal，要求词尾或下一字符不是字母数字。此段末尾为加号时 701 读对应 build，再前进一段。build 仍为零且当前分隔符恰为加号时 767 再试。
2. 首段为 1 且下一分隔是点时，846 取第二个整数作 feature，855 大于 50 拒绝。之后只有对应分隔符为点才读 minor，接下来的下划线才读 update。进入 update 分支后再判 ea，寻找以 -b 结尾的分隔符并在 1119 取对应 build。
3. 非法格式或数字解析错误在 1145 转 IllegalArgumentException，tryParse 对该异常或 null 输入给 null。建命令的编码分支还会独立解析版本字符串，不能省略此区别。

## 命令与输出

toolCommand 新建 SimpleJavaParameters。29 检查至少 9，低于 9 时按 SDK 根下 lib/tools.jar、上一级 lib/tools.jar 的顺序取首个存在项，缺失不在这里报错。104 用文件字符集，118 设置 user.language 为 en。128 再查至少 16，通过时主类为 jdk.javadoc.internal.doclint.DocLint，否则为 com.sun.tools.doclint.DocLint。程序参数依次是 `-Xmsgs:html/private,accessibility/private` 和临时副本路径。

* toCommandLine 经 JavaCommandLineCompositionUtil 新建 LocalTargetEnvironmentRequest。JdkCommandLineSetup 要求存在 SDK 且类型是 JavaSdkType，取不到 VM 可执行路径抛 CantRunException。JavaSdkImpl 对 WSL UNC 的 bin 路径追加 /java，其他交 JdkPathUtilKt 按 Posix 或 Windows 选 java 或 java.exe。InvalidPathException 记录后回退字符串拼接。未打开动态 classpath，按 VM 参数、编码、非空 classpath、非空模块路径、主类、程序参数依序加入。没有模块名，直接给主类。
* 本调用未给 file.encoding，appendEncoding 添加文件字符集并设置命令行字符集。sun.stdout.encoding 与 sun.stderr.encoding 都未设且由版本字符串解析出至少 18 时，再加入这两个编码属性。解析失败捕获 IllegalArgumentException。TargetedCommandLineBuilder 按 run.processes.with.redirectedErrorStream 取重定向标志，默认 false。准备环境失败把 ExecutionException 转 CantRunException。LocalTargetEnvironment 也把重定向标志送入 GeneralCommandLine。
* ExecUtil 选无超时参数的 CapturingProcessHandler.runProcess。CapturingProcessRunner 启动通知，waitFor 成功后补缺失退出码，否则记录日志返回当前 ProcessOutput。取不到退出码给 -1。非零只在 debug 记录退出码与 stderr，随后返回 null。仅零在 171 读 stdoutLines，174 parse，非空才构造 Result。外层 getInfos 的 60 秒等待没有作为此方法的进程超时参数。
* ProcessOutput.getStdoutLines() 先统一换行，按 LF 切分且排除空行。parse 在 28 取当前行，以 `^.+:(\d+):\s+(error|warning):\s+(.+)$` 全文匹配。匹配后要求有下一行并在 70 消耗它，非空且仍有下一行才解析。116 十进制行号减一，124 消耗指示行，139 以首个 `^` 的零基位置为列，缺失保留 -1。只有第二组为 error 才标错误，第三组为消息。没有把指示行文本或诊断头的文件名再与副本核对。

## 映射回文件

1. apply 按当前 PSI 文本的 Java char 遍历，行首表初始 0，每遇 LF 加入其索引加一。224 只做 row 小于表长的检查，没有额外的非负校验。行首加 col 后 250 findElementAt。元素非 null 且 267 严格向上找到 PsiDocComment 才继续。没有把缺失列号当作行首或按制表宽度换算。
2. 280 调 adjust。当前位置为左尖括号或 & 时查其后首个相应闭合符号（右尖括号或分号），索引大于零则范围为当前位置到闭合符号后一个字符，至多到当前元素终点。若当前是字母且前一字符非字母，向右收集字母。字节码 142、145 先 charAt 和 isLetter，155、158 才比较右端是否大于元素 endOffset，等于时仍可能前进。没有附加边界保护，字符串越界会退出本次 apply，由外层 processError 处理。其他情况使用整个元素范围。
3. 287 StringUtil.capitalize 消息，按 error 位取 ERROR 或 WARNING，329 创建注解，336 指定范围，登记带 JavaBundle 的 inspection.javadoc.lint.display.name 文本的 EmptyIntentionAction。382 只在修复上设置惰性查得的 JavadocHtmlLint 显示键，392 创建注解。工具默认 ERROR 没有覆盖输出中的 warning。后续[高亮和 MCP](external-highlights.md)仍用注解器类作归属，批量 inspectionId 可空。

Rust `76d1a4b` 的 `crates/inspect/src/lib.rs` 和 `crates/project/src/model.rs` 经 java_version_for 选择源码版本，`crates/inspect/src/style/javadoc.rs` 负责部分文档检查。未找到同名 DocLint 生产路径。以上说明 IDE 调用了什么、何时读哪些输出，不能推断各外部 JDK 的 DocLint 一定生成相同消息。
