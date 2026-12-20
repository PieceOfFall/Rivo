# get_symbol_info 的两条代码路径

目标为 IU-263.8311.190。取证对象是发行包中的 JVM 实现。REA 7.1.0 的 inspect-artifact 固定归档和成员标识，extract-artifact 取出外层类、嵌套类和协程状态机。工具归档 SHA-256 为 `1c6966fad65d23c293b03aa613925d38200902fe23393bfba1bc83d550337a1f`，公共 MCP 归档为 `169559e1c6f78c10f57c51199b572367450d37b75e51a342ef869a60c0729e02`。用发行包 java-decompiler.jar 还原控制流，用 javap -p -c -l 核对调用和默认值。下文的数字是方法内的字节码偏移。平台和 Java 实现同时用同版 REA 归档清单与类文件核实。

## 调用顺序和失败路径

| 方法 | 指令位置 | 动作及输出 |
|---|---|---|
| CodeInsightToolset.get_symbol_info | 145、159、170 | 报告活动，从调用上下文取 Project，在项目中解析 filePath。路径不沿用批量检查的 trim 和去重流程 |
| 同上 | 180、193、210 | VirtualFileManager.findFileByNioPath 未命中才 refreshAndFindFileByNioPath，仍未找到则以原请求路径报文件不存在 |
| 同上 | 303、425 | checkIndexingInProgress 包住读操作和异步文档计算，取 Pair 和可空的索引提示，构造 SymbolInfoResult |
| Analysis_utilKt.checkIndexingInProgress | 122、196、283、350、367 | 先读 DumbService.isDumb，执行 block，成功后再读一次。任一次为真附加 partialResultReason。两次都为假时提示为空。没有轮询两次之间的索引状态，也不调用检查入口的 awaitExternalChangesAndIndexing |
| CodeInsightToolset$get_symbol_info$2.invokeSuspend | 74、147、208 | 先在 readAction 内取得指针列表和声明信息，再在 coroutineScope 中算文档，最后按换行拼接 |
| 同一类的 invokeSuspend$lambda$0 | 4、21、41、58 | FileDocumentManager.getDocument 为空时报无法读取。PsiDocumentManager.getPsiFile 为空时报无法获得该文件的符号信息。两者均早于坐标校验 |
| 同一 lambda | 77、105、125、151 | 先检查 line 减一能否作为行号，再取该行开头，加 column 减一。仅对最终文档偏移查界。行越界与偏移越界走两条独立错误路径 |
| 同一 lambda | 167、180、199、280、319 | 先 findReferenceAt，有引用才 resolve。随后独立查文档目标并依次 createPointer。只有已解析引用才调用 getElementSymbolInfo，extraLines 为 1 |

DocumentUtil.isValidLine 对负行号返回假，行数为零时只接受内部第零行，其余要求小于行数。isValidOffset 接受从零到文档长度的闭区间。偏移按 Document 的 UTF-16 单位计算，列值没有单独的正数或行尾限制。调用点用 JVM Int 做算术。文末查找引用和文末查找文档上下文各自处理。不能把前者的偏移一起减一。

## 引用分支如何产生声明

PsiFileImpl.findReferenceAt 将查询交给对应 FileViewProvider。这里拿到的是可空 PsiReference。resolve 返回空时声明信息为空，后面的文档处理照常执行。Psi_utilKt.getElementSymbolInfo 的位置计算如下。

1. 偏移 7、21、30、44 取 navigationElement、包含文件、文件 Document 与元素范围。任一缺失就返回空。偏移 77、86 另取 PsiNameIdentifierOwner 的可选名称范围。
2. 设元素起点为 S。若有名称范围，设其起止为 A、B，否则 A、B 都取 S。偏移 161、169 和 207、215 分别计算 min(S,A) 所在行和 max(S,B) 所在行。这个上界不读元素的结尾。
3. 偏移 236 调用 Text_utilKt.getWholeLinesTextRange，从起始行到结束行再加一行。两个行号各自限制在有效范围内，取首行起点和末行终点，末尾分隔符不在范围内。declarationText 在正文前后各加一行 `<…>`。declarationLine 取名称起始行加一，无名称时取正文首行加一。
4. 偏移 253、264、282 使用导航元素所在项目和虚拟文件。虚拟文件缺失时 declarationFile 可空。Fs_utilKt.relativizeIfPossible 优先取 NIO 路径，失败后尝试把虚拟路径转成 Path，再失败或 relativize 抛 IllegalArgumentException 时保留原虚拟路径。
5. 偏移 315 的 name 取自最初解析到的 PsiNamedElement，偏移 361、366 的 language 取自导航元素的语言显示名。源代码与编译类之间跳转时，这两处使用的对象可以不同。

## 文档目标的选择

调用方偏移 196 压入 false，197 压入掩码 4，199 调用 com.intellij.lang.documentation.impl.TargetsKt.documentationTargets$default。被调用方法在偏移 1 检查位 4，在 6 覆盖参数为 true，11 再调 documentationTargets。因此 findTargetFromLookup 实际为真。另一个 JavaDocumentationTarget 的合成构造函数也检查位 4，但该处的默认值是 false，作用于 showAllCandidates。

* 偏移 17、54、62 遍历 platform.backend.documentation.targetProvider。所有扩展的列表按扩展顺序追加，外层不做去重。有结果直接返回。DefaultTargetSymbolDocumentationTargetProvider 从 com.intellij.model.psi.impl.TargetsKt.targetSymbols 取符号，优先引用，其次声明。它内部用 LinkedHashSet 保留每个目标的首次出现。对每个符号优先采用第一个非空 symbolTargetProvider，再依次判断 DocumentationSymbol 和 DocumentationTarget。
* 无结果才在偏移 82 创建 mockEditor。无编辑器返回空列表。偏移 107 的 DocumentationTargetFinder.findTargetElementAndContext 在文末把用于找原始上下文的偏移改成 max(0, offset−1)。实际目标查询仍传原始 offset。依次尝试语言提供器的自定义元素、TargetElementUtil 的目标及调整、引用。多候选引用取其宿主元素，其余引用走 adjustReference。有效目标属于另一工程时抛 AssertionError。写入原始元素指针与来源标志。
* 仍为空时先试参数列表，再试原始元素的祖先注释。文档注释取 owner，普通注释取 parent。找不到目标返回空列表。偏移 137 进入 com.intellij.lang.documentation.psi.UtilKt.psiDocumentationTargets，依次尝试 psiTargetProvider，遇到首个非空列表立即返回，全部为空才构造 PsiElementDocumentationTarget。Spring 的 intellij.spring.core.xml 明确要求 SpringBeanPsiDocumentationTargetProvider 排在 JavaPsiDocumentationTargetProvider 前。

## Java 目标、候选与异步完成

JavaPsiDocumentationTargetProvider.documentationTarget 拒绝非 Java 语言和 PsiJavaFile。以下三种输入先看父调用的 CompletionMemory.getChosenMethod，命中就选该方法，否则以父调用为目标并显式打开 showAllCandidates。

* 方法调用的表达式列表。
* new 表达式的类引用。
* new 表达式的表达式列表。

其余情况下，PsiReferenceExpression 改用父元素，其他元素保持原目标。JavaDocumentationTarget.createPointer 保留目标和原始上下文的智能指针及候选开关。目标指针失效返回空，原始上下文失效允许继续。

JavaDocumentationTarget.generateDoc 的字节码分支如下。候选选择只决定文档，不能反推前面声明分支一定 resolve 成功。

| 目标 | 分支 | 结果 |
|---|---|---|
| 方法调用 | 32 至 61，未强制展示候选时调 resolveMethod | 成功则递归生成所选方法的文档，仍传原始上下文 |
| 方法调用 | 70，要求候选或未解析 | JavaDocumentationProvider.getMethodCandidateInfo 以 true 调 getReferencedMethodCandidates。空集用调用文本产生未找到消息。唯一 PsiMethod 用 generateDocStatic 且原始元素置空。其余复制候选并按调用文件执行 JavaMethodsConflictResolver.filterSupers，再按剩余顺序取方法，用候选替换器和格式参数 259、2 显示签名 |
| new 表达式 | 84 至 113，未强制展示候选时调 resolveConstructor | 成功则递归生成构造器文档 |
| new 表达式 | 118 至 172 | 求类引用并解析，非 PsiClass 或缺失则返回无 HTML、无 URL 的结果 |
| new 表达式 | 177 至 214 | 取该类的 constructors。一个候选用 generateDocStatic 并保留原始上下文。多个候选按数组顺序列出，以空替换器和参数 259、3 格式化。不调用上面的 filterSupers |
| 无显式构造器或其他元素 | 193 的空数组分支跳到 215，216、226 分别取 URL 和生成 HTML | JavaDocInfoGeneratorFactory.create 用元素及其工程创建生成器，generateDocInfo 接收 URL 列表，JavaDocExternalFilter.filterInternalDocInfo 处理生成结果 |

两种候选列表的链接都用 JavaDocUtil.getReferenceText 指向目标，签名先转义 XML 实体。零个方法候选与零个构造器走不同路径。

1. CodeInsightToolset$get_symbol_info$2$results$1.invokeSuspend 在 124 为每个指针调用 ImplKt.computeDocumentationAsync，使用 Default 调度器。165 awaitAll，185 filterNotNull。调用方以列表次序拼接，不能按子任务完成的先后重排。
2. ImplKt$computeDocumentation$2 在 72 的读操作内解引用和 computeDocumentation。目标消失或返回 null 时该项为空。DocumentationData 直接使用，AsyncDocumentation 在 147、169 取出并调用 supplier。其他类型触发 IllegalStateException。外层没有把计算异常统一转成空字符串的 catch。
3. JavaDocumentationTarget$computeDocumentation$1 在 58 再次进入读操作生成本地文档。无 URL 直接使用本地 HTML。存在 URL 时在 108、144 切到 IO，逐个尝试 JavaDocExternalFilter.getExternalDocInfoForElement。首个非空字符串成功。该方法捕获 ProcessCanceledException 时停止遍历，IndexNotReadyException 继续抛出，HTTP 状态异常和其他 Exception 记录后继续。这个特定循环的处理不能推及其他取消位置。
4. 远端成功时 188、194 使用列表第一项作为 externalUrl，即便前面的请求失败。无成功项回退本地 HTML，仍空则过滤。MCP 此处只对每项 getHtml 调用 HtmlToMarkdownConverterKt.convertHtmlToMarkdown，再以单个换行拼接。零项产生空字符串。symbolInfo、documentation、partialResultReason 分别写入 SymbolInfoResult。

## Rust 对照和未解依赖

* [严格模式入口](../../../crates/engine/src/tools/code/navigation.rs)的 documentation_position 已按整篇 UTF-16 偏移检查，并有 ASCII 快速路径。它先读工程文本，使用较宽的整数，解码失败、代理项中部、二进制文档、目录及极端偏移需要保留为独立分支。
* 同一文件的 info 通过 [Resolver.navigation_at](../../../crates/java/src/resolve/mod.rs) 得到一个定义，再按是否落在该定义的名称上选择是否显示声明。失败后逐次走[编译库](../../../crates/classpath/src/compiled/mod.rs)、[SDK](../../../crates/classpath/src/sdk_docs/mod.rs)、MapStruct、包、注释、不可解析调用、前一列和[补充文档](../../../crates/classpath/src/documentation.rs)。需要分别核实哪些路径实际产生引用、哪些只产生文档、哪些同时产生多个目标。
* [symbol_info_from](../../../crates/java/src/navigation.rs) 用源文件哈希验证版本，基于定义和跨度构造片段。IDEA 取导航元素后才决定范围、文件和语言，名称取原始元素。两者同名不足以证明声明身份一致。
* 当前静态范围覆盖入口到上述分派点。文件视图与引用提供器、引用解析和歧义、符号目标与各插件的拦截条件、Java 方法选择、智能指针恢复、源码导航、文档正文与转换器仍需分别沿代码追踪。这里不以回放结果代替这些方法的实现证据。
