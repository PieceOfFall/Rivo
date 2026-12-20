# 注入高亮如何返回宿主

IU-263.8311.190。两个检查入口在[主检查](main-passes.md)构造 InjectedGeneralHighlightingPassFactory 的 14 号 pass，整篇文档、完整更新、没有 reducedRanges、无编辑器、非批量，运行注解器、访问器和错误元素。下文数字是对应方法内的 JVM 偏移。局部检查的注入任务由另外的检查引擎调度。

## 选择宿主和注入文件

* InjectedGeneralHighlightingPass.collectInformationWithProgress 先查 `editor.injected.highlighting.enabled`，lib/util-8.jar 中 registry.properties 默认 true。关闭则不收集。Divider.divideInsideAndOutsideAllRoots 用 GeneralHighlightingPass.SHOULD_HIGHLIGHT_FILTER 按根要求 HighlightingLevelManager 存在且 shouldHighlight。把各根 inside 合并，outside 另合并。按宿主文件语言取片段颜色键，创建并发的 FileViewProvider 集合。ManagedHighlighterRecycler 的标识为 IGHP。
* processInjectedPsiFiles 在读权限下，先取整个宿主 PSI 文本范围中的缓存窗口。每窗口查取消，152 起要求窗口有效、存在缓存 PSI、能取到有效宿主且工程未释放。再要求全量更新或限制范围包含整个宿主，以及 reducedRanges 为 null 或其中有一项包含整个宿主。把宿主放入 HashSet。
* 300、308 分两批 processInjectableElements。先经[类映射](injection-lookup.md)过滤，再逐个查取消，满足 isInjectable(t,false) 的文件系统项、注入宿主或非叶节点才入同一集合。具体注册见[宿主表](injector-host-types.md)。
* 以宿主数设置进度，346 由 JobLauncher 并发遍历集合的列表副本。逐个 enumerateEx(element,file,false)，禁止向上找。回调 7 将注入文件的 view provider 加入并发集合，成功才在 18 调 visitor.visit。一个宿主可能得到多个文件，同一视图从多个宿主出现只处理一次。控制流异常重抛，其余走 LOG.error，正常离开处理块后推进进度。并发调用返回 false 抛 ProcessCanceledException。
* 结果接收器先通知 updater.psiElementVisited，在列表非空时才加锁 addAll（lambda$collectInformationWithProgress$4 的 50）。完成后在相同锁内 removeInfosForInjectedFilesOtherThan。getInfos 在锁内取原列表。没有按宿主位置排序的指令，不能由枚举源文件的顺序推断组间先后。

## 注入根和访问器

runAnnotatorsAndVisitorsOnInjectedPsi 必须能从缓存取到注入 PSI 的 DocumentWindow。65 处理背景，69 创建注入文件的 AnnotationSession，93 设置**宿主** pass 的优先范围、限制范围和当前最低严重度。Divider 再对子文件各根用**注入文件全文**作为两个范围。

每根取 inside，outside 传空列表。启用注解器时将窗口、两列表、访客任务和结果接收器交给 AnnotatorRunner.runAnnotatorsAsync，否则直接执行访客任务。访客任务创建 HighlightVisitorRunner，传注入 PSI、配色、运行访问器和错误元素开关。createHighlightVisitorsFor 回调内，lambda$runAnnotatorsAndVisitorsOnInjectedPsi$2 的 0–10 取 `max(1, inside.size / 100)`，23、26 分别压入 false、true，46 调 runVisitors。createInfoHolder 取当前 HighlightInfoFilter 扩展及本次配色，缺失配色回全局。每批空列表直接送出，非空则逐条展开到宿主。访客创建及执行返回后，在 lambda 后缀 1 的 48 生成语法高亮。访问器的适用性独立判断，见[普通高亮](general-highlighting.md)。

## 两套位置和行末标记

1. 访客经 createPatchedInfos。初始 ProperTextRange 用 HighlightInfo 的 startOffset/endOffset 字段。57 调 intersectWithAllEditableFragments，逐个交集在 112 用窗口 injectedToHost。交集和边界选择见[坐标转换](injection-offsets.md)。没有交集则该项没有宿主结果。
2. AnnotatorRunner.addConvertedToHostInfo 先在 23 调 HighlightInfoB.isAcceptedByFilters。来自注入且有窗口才走 68 的 addPatchedInfos，否则添加原项。此处 TextRange.create(Segment) 调 getter。HighlightInfo.getActualStartOffset/getActualEndOffset 在 9、18 判 highlighter 是否存在且有效，有效在 29 读当前高亮器位置，其他在 22 读原字段。两条路径可能从不同位置开始。
3. 各段都重新检查原条目的 isAfterEndOfLine。若置位，在宿主文档取映射终点所在行的行尾。终点**严格小于**行尾时（访客 160）清掉行末标记，并将宿主终点加一。其余保留原范围和标记。访客 197 用 copy(false).range，仍须行末处理时 216 调 endOfLine，224 无条件创建。注解器对应位置为 58、97、145、182、201。
4. copy(false) 仍带样式键或显式属性、描述、已转义提示、文件级标记、严重度、非零导航偏移、问题组、gutter 图标及非零组号。创建时还保留延迟修复和 toolId。不能把全部标志、已登记修复一并复制。
5. 访客 242 通过 findRegisteredQuickFix 遍历去重后的描述符。没有单独范围时使用 fixTextRangeScalar。对**每条新诊断**重新将每项修复范围与**所有**可编辑片段相交、映射、withFixRange。每个描述符一批 registerFixes 到该诊断和宿主文档，248 markFromInjection。注解器汇总各修复，在 247 一次登记，252 标记来源。诊断自身的某个交集范围不限制修复只能覆盖这一段。

## 背景、词法范围和 MCP 门槛

highlightInjectedBackground 对能取到宿主的每段，将 rangeInsideHost 平移宿主起点，空范围跳过。类型 INJECTED_LANGUAGE_BACKGROUND。颜色键非空、宿主未实现 InjectionBackgroundSuppressor、SUPPRESS_INJECTION_BACKGROUND 用户数据为空时才设颜色。仅段数小于 100 才把语言显示名、冒号加空格和注入全文作为提示。无条件创建，设注入标记、INJECTION_BACKGROUND_TOOL_ID 和组号 -6。

语法范围来自 InjectionRegistrarImpl.obtainHighlightTokensFromLexer。使用解码串、最终语言和全局配色。关联文件类型的语言与目标一致且有 FileTypeEditorHighlighterProviders 时走对应高亮器，否则用语法工厂和 LexerEditorHighlighter。从 0 迭代，起点到达或超过段尾则换段，更新前一边界。剪掉前缀，末端超出扣除后缀的界限时截断，并保留跨段剩余区间。UnfairTextRange 允许倒置，但 TextRange.isEmpty 在起点大于等于终点时成立。非空范围 429、462 调 escaper.getOffsetInHost，参数为解码偏移减去前一边界和前缀长度，另传当前段在宿主内的范围。返回 -1 时分别用段起点、终点，后者同时更新前一边界。516 建 TokenInfo，包含类型、范围、宿主序号和属性键。

InjectedLanguageUtil.processTokens 逐个查取消、跳零长，换段时取宿主起点，宿主丢失直接返回。平移后调用 InjectedLanguageFragmentSyntaxUtil.addSyntaxInjectedFragmentInfo。非空范围先添加 ERASE_MARKER。LayeredTextAttributes.create 按键顺序合并非空属性，空结果或仅一个 HighlighterColors.TEXT 键只擦除，其他再加一条分层属性。两者均为 INJECTED_LANGUAGE_FRAGMENT，标记注入，传入 INJECTION_SYNTAX_TOOL_ID 时组号也是 -6。

HighlightSeverity.INFORMATION 为 10。HighlightInfoType 的 SYMBOL_TYPE_SEVERITY 为 8，语法为 6，背景为 7。[两个入口](lint-entry.md)最低可选 WARNING 为 300。背景和词法条目即使进入聚合也不通过这个门槛。映射过的访客和注解器诊断保留自己的严重度，不能按注入来源整体丢弃。

## Rust 对照

`76d1a4b` 的 `crates/inspect/src/lib.rs` 中 Analyzer::check 及 `crates/inspect/src/source.rs` 的 Collector::source 未见上述按注入视图调度并展开诊断的 pass。`crates/java/src/resolve/injected.rs` 中 Offsets::original 要求单个片段能容纳原范围。`crates/inspect/src/unused/entry.rs` 的 injected 参与判断声明是否为入口，与此处的语法注入分开。后续须核对各注入器的内部触发条件、局部检查的独立分发和缓存更新。此处只核代码。
