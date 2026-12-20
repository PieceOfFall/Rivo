# 从 GeneralHighlightingPass 到逐节点检查

以下为 IU-263.8311.190 同版类文件和扩展声明的静态复核，接[主检查](main-passes.md)的 ID 4。方法中的数字为 JVM 指令偏移。根、节点和访问器有各自的选择条件。

## 文件和根

`HighlightingSettingsPerFile.getHighlightingSettingForRoot` 对没有虚拟文件的根强制高亮。有虚拟文件时先查 URL 对应的根设置数组。单语言根索引为 0，多语言按 `PsiUtilBase.LANGUAGE_COMPARATOR` 即语言 ID 排序，通过 `provider.getPsi(language) == psiFile` 定位，找不到根会抛异常。没有对应槽位时按扩展顺序取当前索引状态下第一个非空默认值，再退到全局 essential 模式或强制高亮。

* `UntrustedFileHighlightingSettingProvider` 排在前面，不可信文件可得到 `SKIP_INSPECTION`。阅读模式已启用、隐藏警告、文件有效且模式匹配时，`ReaderModeHighlightingSettingsProvider` 也给出该设置。生成源由 `GeneratedSourcesFilter.findFirstMatchingFilter` 判断，Java 交给 `JavaProjectRootsUtil.isInGeneratedCode`。合成的 outsider 文件由 `SyntheticPsiFileHighlightingSettingProvider` 处理。这些默认项都受显式根设置影响。
* `shouldHighlight` 只排除 `SKIP_HIGHLIGHTING`。`shouldInspect` 还排除 `SKIP_INSPECTION`、无效虚拟文件、没有扩展允许的工程配置文件、在库作用域但不在内容根中的文件，以及超过智能分析上限的文件。`SingleRootFileViewProvider.isTooLargeForIntelligence` 先看文件或原始文件的免检标记，再看轻量虚拟文件的显式过大标记，否则按扩展名取大小阈值，严格超过才算过大。
* `runEssentialHighlightingOnly` 需要当前根是 ESSENTIAL 且 daemon 没有请求重启以补全高亮。一个根即使能被普通高亮访问，也可能无法执行某个 Java 访问器、局部检查或外部检查。
* `setHighlightingSettingForRoot` 按 URL 改根数组，所有槽位都为 NONE 时移除。随后增加修改计数、发布设置变化。此数组与下面的节点缓存分开维护。

## 节点分区

`GeneralHighlightingPass.lambda$collectInformationWithProgress$1` 在 44 调 `Divider.divideInsideAndOutsideAllRoots`，传入恒真的根筛选器。由 view provider 枚举全部 PSI 根。回调再用 `shouldHighlight` 分出可访问与不可访问的根。后一组走清理已有高亮的路径。主检查使用空 updater。

1. `Divider.divideInsideAndOutsideInOneRoot` 在根的 user data 中保存一张带修改戳的表。修改戳失配时在 86 尝试原子替换并重新取表。键是限制范围，值为分区结果的软引用。在 125 检查旧的优先范围是否**包含**新的优先范围。包含且对象未回收就返回旧结果。否则重算，在 206 写回、216 交给回调。完整限制范围相同时，先使用大优先范围再使用小优先范围，可能复用同一个分区。并发重算也会影响之后读到的值。
2. 内层重载按第一个子节点和下一兄弟推进，显式保存待恢复的父节点、下一兄弟和起点。遍历中在 112 检查取消，150 询问 `elementsToHighlightFilter`，202 取首子。过滤器否决时不下降。正常叶子按文本长度推进偏移，回溯时在 239 弹出起点。仅完整落在限制范围的节点参与分组。265 测试是否完全包含在优先范围内，275 或 288 分别追加。子节点先于父节点，不能按起点排序替换。父链另从最后一个 outside、最后一个 inside 或公共父节点开始向上收集。
3. 每根 inside 的最后一项若为 `PsiFile` 且非 `PsiCodeFragment`，从该根 inside 移除并追加到该根 outside。各根的两组分别拼接。两个列表全空直接成功，否则在 344 进入 `collectHighlights`。这里没有将 Divider 的单独 parents 列表再追加一次。
4. `collectHighlights` 创建 `AnnotationSessionImpl`，为注解器和访问器各自使用的 session 设置优先范围、限制范围和最低级别。进度块长取 1 和两列表总长整除 100 的较大值。最终输出处仍有[级别比较](lint-entry.md)。

## 访问器

`HighlightVisitorRunner.cloneAndFilterHighlightVisitors` 从项目扩展列表取模板，在 99 检查索引可用性，RainbowVisitor 还要求配色方案为该语言启用彩虹标记，135 调 `suitableForFile`，145 克隆。251 汇总克隆的 `supersedesDefaultHighlighter`。只要已有替代者，就不会在 291 加入默认访问器。没有替代者时还要看 `highlightErrorElements`。本版静态声明有 24 项，最终按文件和运行环境决定。

* 普通 Java 的 `HighlightVisitorImpl` 要求不只运行 essential、文件实现 `PsiImportHolder`，且本身不是注入片段。它会替代默认访问器。`JavaNamesHighlightVisitor` 也接受 `PsiImportHolder`，`TodoHighlightVisitor` 接受全部文件，其 `analyze` 在遍历后查 TODO。一个访问器替代默认访问器不影响其他合格访问器。
* `runVisitors` 为每份克隆分别创建 holder 和跳过父节点的集合，交给 `JobLauncher.invokeConcurrentlyUnderContextProgress`。每份在 `visitor.analyze` 的回调内先交付遍历前已加入 holder 的项，跑优先区，再跑其余区，保存结束时 holder 大小。`analyze` 正常返回后交付该下标之后新增的项。前后两批使用两个专门的假 PSI 元素。因此分析后附加的未用 import 不会被当作最后一个普通节点的输出。
* `runVisitor` 对每个节点先检查取消。若当前节点不是传入的文件本身、有子节点、已在跳过集合且有父节点，就将父节点继续加入集合，跳至 334，仍向结果接收器报告这一轮的空列表。正常节点在 184 调 `visit`，只取 holder 自进入该节点后新增的项。严重度对象与 ERROR 相同且没有强制访问父节点时，在 298 加入父节点。两个分区共享该访问器的集合。唯一静态 `highlightRangeExtension` 是 `KotlinDiagnosticHighlightVisitor`，只对 `KtFile` 强制访问父节点。
* 单节点抛 `IndexNotReadyException` 时在 194 退出本次列表的循环。其他 Exception 先重抛控制流异常，普通异常记录首次失败。`analyze` 外层异常继续传播。结果的 toolId 取访问器的类，group 为 -6。结果接收器在 342 被调用，随后清空临时列表。文件列表接收的是逐项追加的内容。
* `runVisitors` 有布尔返回值。`GeneralHighlightingPass.lambda$collectHighlights$0` 在 27 调用它，30 的 `pop` 丢弃返回值。无注解器时运行该 Runnable 后返回 true。有注解器时 `collectHighlights` 的 173 返回的是 `runAnnotatorsAsync` 的结果。该结果为 false 时外层 414 调 `cancelAndRestartDaemonLater`，取消当前进度并安排重启，普通模式随机延时小于 100 毫秒，单元测试为零。不能把单个 visitor 的 false 直接等同于这一分支。

## 注解器

`AnnotatorRunner.runAnnotatorsAsync` 在 50 连接 inside 和 outside，57 计算支持的语言，98 启动 `processConcurrentlyAsync`。访问器的 Runnable 是该调用的并行回调。直接处理路径先执行回调，多任务路径先 fork 再回调。两条来源没有跨线程的固定交付顺序。

1. `calcSupportedLanguages` 收集节点语言及所有传递方言。`LanguageExtension.allForLanguageOrAny` 先沿当前语言到基语言收集，再附加 ANY，当前为 ANY 时只取一次。普通结果缓存在语言对象的 user data，扩展变化触发对应语言及派生语言的缓存清理。
2. 去重键用实现类的哈希与类相等。首次遇到模板在 171 通过反射创建新实例，176 放入 map，186 添加所支持的语言。一个实现匹配多个语言时只运行一份。直接声明给 JAVA 的有 `JavaDocAnnotator`，空语言声明包括 `HyperlinkAnnotator` 和 `SpringSecurityRoleELExpressionReferenceAnnotator`。方言和基语言仍会扩展候选。
3. 每个任务用 `tryRunReadAction`，按该注解器建立 holder。逐节点核对支持语言、当前索引状态和文件，检查取消。`AnnotationHolderImpl.runAnnotatorWithContext` 设置当前元素再调 `annotate`，忽略该次索引未就绪，其他异常先检查控制流再报告。这里与访问器遇到索引未就绪时退出当前列表的处理不同。
4. 按 holder 调用前后的长度差取得新增注解。`HighlightInfo.fromAnnotation` 保留范围、消息和注解级别，优先处理显式样式，按问题类型映射未用、未知、弃用、待移除、潜在问题，否则按级别换类型。主检查 `batchMode=false`，走普通修复列表。注入视图先打标记，经筛选后若使用 `DocumentWindow` 再映射到宿主。每个被访问元素都交付本次新增列表，可能为空。

## 过滤器能看到什么

`HighlightInfoB.create` 在 1 先生成对象并附加修复，79 再调 `isAcceptedByFilters`。`range(TextRange)` 仅传起止，`range(PsiElement, …)` 还设置元素。没有 PSI 元素时第一次过滤收到的文件可为空。`HighlightInfoHolder.add` 又以实际上下文文件逐个调用过滤器，全部接受才将错误计入计数并入列表。普通注解器在 `addConvertedToHostInfo` 用当前文件过滤。不能把不同路径合成一次只依赖文本的过滤。

`HighlightInfoFilterImpl` 对原始文件是已编译 PSI 的情况只接受 SYMBOL_TYPE_SEVERITY。否则含已注册修复或在测试模式时放行。常规分支允许擦除标记，或属性非空且满足属性有内容、级别不同于 INFORMATION、有栏图标、有提示之一。`SyntheticPsiFileSupport.HighlightFilter` 拒绝 outsider 文件的 ERROR。其他插件的过滤器仍按扩展顺序参与，任一拒绝即停。

## Rust 对照

`76d1a4b` 的 `crates/inspect/src/source.rs` 中 `Collector::source` 先上报 `unit.diagnostics`，非空便返回，因而跳过本方法内的抑制范围构造、import 和后续声明分析。外层 `Analyzer::check` 仍会继续调用其他生产者。上面的 IDEA 父节点跳过依附于一份 visitor、一次遍历和一个父链，不能据此推出 Java 文件的所有检查都停止。`crates/inspect/src/lib.rs` 的 `Collector::add_from` 处理按 ID 查 profile、抑制和最低级别，未表达这里的多根分区、不同 holder 和过滤文件上下文。本文仅核实代码，后续需继续追 Java 各 checker、插件专用条件及注入范围转换。
