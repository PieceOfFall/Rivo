# 共享语义复核

按[执行方案](../IDEA_ALIGNMENT.md)追踪各个入口。IDEA 构建、REA 和六个工程见[固定输入](round10-six.md)。下表记录目标构建中确认的依赖。每行只覆盖所列分支，未证明其余行为相同。

## 入口和依赖

| 使用者 | IDEA 的执行链及关键输入 | Rivo 对应位置 | 未闭合的边界 |
|---|---|---|---|
| get_file_problems、lint_files | AnalysisToolset 的两个入口调用 collectLintFiles，按文件与最低严重度创建 LintFilesCollectorRequest，再进入 LintFilesAnalysisSupportKt。单文件入口从首项提取错误和超时，批处理保留工具 ID | [file、batch](../../crates/engine/src/tools/code/inspection.rs) → [Analyzer](../../crates/inspect/src/lib.rs) → [Java 来源和遍历](../../crates/inspect/src/source.rs) | 上游调度顺序、部分检查、跨文件和 SDK 事实。批处理独立验证未分析项和超时 |
| get_symbol_info | CodeInsightToolset 用文档行起始位置加列偏移，校验文档范围。PsiFile.findReferenceAt、resolve 和 DocumentationTarget 指针分别参与定义位置和文档。文档 HTML 经 HtmlToMarkdownConverterKt 转换 | [info](../../crates/engine/src/tools/code/navigation.rs) → [源码与库](../../crates/classpath/src/documentation.rs) → [Java 文档](../../crates/java/src/navigation/java_doc/mod.rs) | 测试依赖、相对链接、注入代码解析、空白。先前的推断见[声明契约](round10-inference.md) |
| analyze_calls | AnalysisToolset → CallHierarchyAnalysisSupportKt.analyzeCalls 校验查询、深度、子项偏移、预算 → CallHierarchyAnalyzer.analyze 选择入口、方向、引用、节点、分页和渲染 | [calls](../../crates/engine/src/tools/code/navigation.rs) → [调用解析](../../crates/classpath/src/calls)与源码解析器 | [调用复核](round10-calls.md)中 JShell 合成节点的身份和进程计数、来源选择 |
| 四项共用 | 模块源码根、依赖顺序、SDK、声明身份、可见性、方法适用性、重载和契约 | [工程](../../crates/project/src)、[类路径](../../crates/classpath/src)、[语法](../../crates/syntax/src)、[Java 解析](../../crates/java/src/resolve) | 需要核对每个使用者实际采用的范围和事实来源。整库检索可命中的类未必对当前文件可见 |

## 检查结果的来源

目标构建的 intellij.mcpserver.toolsets.jar 由 REA 提取，归档校验值前缀为 1c6966fad65d。Fernflower 未能完整还原 LintFilesAnalysisSupportKt 的协程，用同一份 class 的 javap -c -p 复核。runLintMainPassesAttempt 进入 DaemonCodeAnalyzerImpl.runMainPasses。createLintFileResult 的指令顺序为 asSequence、filter、map、toList。createLintProblem 从 HighlightInfo 取 startOffset、severity、inspectionToolId 和 description，行列由 Document 决定。Daemon 按 pass 汇入 getInfos()。MCP 层没有再排序。仍需按实际 pass 和访问器核对来源与同位置多条问题，不能以最终响应的字面顺序反推出通用排序键。

## 起点验证

沿用 5a6320a 的[六项目原始对照](round10-six.md)。阶段开始时在工作区重跑了 Sample 方法契约与索引快照的两项失败用例。原 Sample.java 另查一次重载，5 个 IDEA 响应完整相同。快照按项目数据逐字节检查，并与普通视图独立对照。另存了尚未验收的 SDK 搜索优化以隔离行为对照。工具清单测试在空表时失败，补齐 89 项后与原有两项协议测试一并通过。

## 文件作用域、项目回退与库身份

JavaResolveScopeProvider.getResolveScope 和 ResolveScopeManagerImpl 使用 TestSourcesFilter.isTestSources 与 moduleWithDependenciesAndLibrariesScope，随后叠加平台模块与语言级别。JavaDocUtil.findClassFromRef 先调用 resolveReferencedClass，失败时在 projectScope 找项目类，短名还会查当前目录的包。findClassOrPackage 的 findPackage 可看到项目和库包。JavaDocInfoGenerator.getElementForRelativeLink 则在原上下文的 resolveScope 查类，未采用上述项目类回退。检查入口中用于判断“不可访问”的扩展候选仍要保留。

用已有依赖测试的 ext.Storage 和 extra.Target 构建生产、测试两个源码根，库仅以 TEST 引入。先查生产，再查测试，最后切回生产。58 次 get_symbol_info 中原版完全一致 22 次。生产源码里的 ext.Storage、fetch(String)、嵌套 Sender.send() 和 configure(String) 为普通文本，测试文件有链接。fetch(long) 始终无链接。两个源码根都能通过内联 link 导航到测试源码 extra.Target.use()，相对 HTML 链接则仅在测试根可达。两个根均能引用包 extra、ext 及 JDK。另取 45 项相对路径与真实第三方库对照，完整一致 32 项。首个分歧出在快速文档复用全库目录解析候选，既忽略了编译范围，也漏查了项目源码构成的包。

首轮收窄路径后，成员链接正确，类名本身仍被当作包。JavaPsiFacadeImpl.findPackage 调用 finder，JavaFileManagerImpl.findPackage 通过 PackageIndex 查目录与包文件。Rivo 的类名索引把目录分隔符和嵌套分隔符都写成点。ext/Storage$Sender.class 只能证明包 ext 存在，不能证明 ext.Storage 存在。包查询还需要查看原始归档路径中的目录边界。诊断与文档共用这个判断。

## 相对 HTML 链接的转换

JavaDocInfoHtmlPrinter.sanitizeHtml 对解析出的锚点调用 JavaDocInfoGenerator.createReferenceForRelativeLink。getElementForRelativeLink 先分离第一个井号，缺少路径时采用当前声明类，其他路径只接受大小写不敏感的 htm 与 html。只剥离开头的 ../，每层对应一个包。package-summary 查包，其他路径查类。字段和方法只从目标类声明中选择。找不到类时保留输入，类存在但无匹配成员时用三个井号保留片段。

JavaDocumentationProvider.getHtmlMethodSignatures 依次尝试 JDK 10、8、5 的格式。对应的 PsiFormatUtil 参数标记为显示类型、全限定类名及非顶层原始类型。JDK 10 去掉空格，构造器使用 &lt;init&gt;。JDK 8 把括号和逗号空格转成连字符，数组后缀转为 :A。JDK 5 保留参数分隔空格。匹配后 JavaDocUtil.getReferenceText 决定 PSI 导航文本。已用源码方法、JDK 数组以外的重载、源码字段、未解析片段、跨包、越界路径、测试依赖、单双引号和外部地址作为对照。初次公开回归在 java.lang.String 的相对链接处失败。

## 源码包与类引用的区别

进一步在上述生产、测试文件分别调用 get_file_problems 和 lint_files。IDEA 的 38 和 29 条问题中没有指向 extra 包的告警，Rivo 两侧均多报这一项。PsiJavaCodeReferenceElementImpl.resolve 的类或包路径会回退到 PACKAGE_NAME_KIND，经 JavaPsiFacade.findPackage 查询包索引。检查解析器原本只认可当前包和归档包。要与快速文档共用源码包的精确名称和子包判断，保留类与成员的独立可访问性判断。不能把 extra 的存在扩展到 extr、extra.Missing 或相同拼写的类型名。

## 正文与第一张表之间的换行

HtmlToMarkdownConverter.handleStartTag 在 TABLE 开始时依次调用 addNewLineIfNeeded 和 addNewLine。前者仅在已有内容且行末没有换行时补一行，后者无条件追加一行。convert 在整体转换结束时才 trim。Rivo 的正文与标签表由两个渲染器拼接，原先会把正文末尾的两个换行压缩，并对正文开头的引用和表格过早 trim。将同一 @since 接在十二种正文后，涵盖段落、单个和连续 br、列表、引用、预格式文本、嵌套表、无正文。原版 7/12，额外的首录差异见 Commons Lang 的 ExtendedMessageFormat。

24190e6 发布版直接回放，文件范围和链接对照分别为 58/58 与 45/45，配套的两份单文件和两份批量检查响应为 4/4。六项目符号首录从 268/293 增至 270/293，另外三项完整响应与 021be6c 相同。其后修正表格间距，含十二种正文的 58 项文档集成测试通过。

## 注入文件的标识符和重载表达式的类型

同一 IU-263 运行中，以 ChainRecovery.java 录制 10 个 get_symbol_info 和 6 个 analyze_calls。24190e6 分别为 1/10 与 3/6。两个相互独立的分歧如下。

* JavaDocInfoGenerator.generateJavaSnippetBody 遍历注入文件的 PsiIdentifier 叶节点，只给解析到片段外成员的标识符添加导航。宿主 import 参与解析，位置仍在宿主文件。Rivo 的 snippet_view 把两种导入合在一起，links 把宿主的字节位置也投回了片段，甚至在缺少声明的表达式中给一段任意文字加链接。保留作用域并区分位置来源。
* PsiMethodCallExpressionImpl.TypeEvaluator.fun 对 multiResolveImpl 返回的每项调用 getResultType，应用替换与擦除。任一结果没有类型时停止。相同类型直接保留，类型不同则调用 GenericsUtil.getLeastUpperBound，包括共有父类和最小的共同接口。只有解析到唯一声明时才链接该方法，后续调用用表达式类型解析。Rivo 的 choose 在歧义时只保存候选标识，成员查找在适用性失败时也可能丢弃全部类型。文档入口对单一方法的回退无法为下一层表达式提供类型。调用树和文档共用此解析过程。必须分开验证重载链接、后继调用、找不到方法、不相关返回、共有基类、错误实参以及不存在唯一目标时的写入安全。

普通 Java 源码的 29 个表达式同时查询上游声明和下游调用。24190e6 在 58 个符号响应中匹配 3 个，5 份调用树匹配 2 份，21 个 finish 调用只找到 1 个。JavaMethodsConflictResolver.resolveConflict 先按参数数目、签名、可见性及静态上下文筛选，唯一者提前返回。checkApplicability 保留最高层级，层级为 1（不可用）时 checkSpecifics 不会任意挑选。MethodCandidateInfo.getPertinentApplicabilityLevelInner 对需要推断实参的泛型方法通过 InferenceSession.initExpressionConstraints 检查。ExpressionCompatibilityConstraint.reduce 接受没有类型的非 poly 引用和未解析的类，poly 调用还需建立嵌套推断会话。无会话时约束失败。普通方法的参数检查不能用相同规则放行。JavaDocumentationProvider.getMethodCandidateInfo 对无法绑定的调用另取所有候选，过滤父声明，按候选替换显示签名。没有候选时同样给出文字提示。此显示路径与重构的唯一目标检查应分开。

## 文档和调用树的注入生命周期

JavaDocInfoGenerator.generateJavaSnippetBody 获取注入 PSI 会构造 JShell 根类和各语句的 holder 方法。PsiJShellRootClassImpl 与 PsiJShellHolderMethodImpl 分别在实例化时使用独立的静态计数器。调用树搜索按被查方法名过滤宿主注释，快速文档按打开的注释访问。原先 Rivo 只有调用树会触发编号。在同一构建的独立会话中，ChainRecovery 直接先查 finish 再查 complete 的后者编号为 9，在从上到下查看十条文档后查同一组调用的编号为 5。首次回放把先后两组拆成两个独立进程，输入历史不同。保留首录并增加直接、顺序和逆序会话，各自从空缓存对照，不替换编号。

使用 8u514 真实 SDK 的追加对照发现，外部类的空候选、存在但参数错误的重载和构造器也有各自的展示路径。Integer.parseInt 四个实参时仍列出 Java 8 两个候选。项目源码索引不含 SDK 声明，不能利用源码候选为空推出 SDK 没有候选。此次将该路径限定在可追溯至源码类的接收者，外部类仍交给独立的编译类与目标版本 SDK 查询。保留原有高版本主机模拟 Java 8 的版本隔离测试。真实 JDK 的候选与本地变量展示需另作对齐。

逆序查看相同的十条文档后，complete 的编号为 4。添加三个顺序的回归，包含每个方法的调用者和重复使用次数。五项新增测试及原有文档、重命名 95 项全部通过。初版同时报告 Java 8 SDK 的空候选导致原版本隔离用例失败，分离外部接收者后原测试未修改且通过。

## 有效参数与层次导航的独立反例

全量测试中的 Legacy.java 另加原测试的 Invalid 两个方法，直接对同一源文件运行 IDEA 的 analyze_calls。Bounded.write(T) 和 write(String) 都不适用时，wrong 的出站调用为空。对 Store<Token>.append(Marker)，IDEA 却返回唯一的 sample.Store.append(E)，即使该调用的实参类型不合法。新增的普通 single(Token) 传入数字也会返回 single(Token)。这与 JavaMethodsConflictResolver 中唯一候选在适用性前返回一致。保留原测试的两个反例在增强模式检查，严格模式另外逐项断言 IDEA 的空树和唯一目标。恢复的目标不能成为写操作或方法适用性证明。
