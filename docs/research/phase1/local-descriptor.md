# 局部检查的描述符从何而来

IU-263.8311.190 的两条 lint 入口共享 [InspectionRunner 与持有器](local-execution.md)。以下沿同版 class 的方法区分注册当时的输入和生成高亮时的读取。偏移为各自方法内部的字节码位置。

## 先选构造路径

| 入口 | 交给描述符的内容 |
|---|---|
| `ProblemsHolder.registerProblem(PsiElement,...)` | 缺省用 GENERIC_ERROR_OR_WARNING。选用 holder 的 onTheFly，单元素两端相同，可附相对范围和多个修复。`registerPossibleProblem` 传固定小写消息 `possible problem` 和 POSSIBLE_PROBLEM。 |
| 引用重载 | 未指定时走 LIKE_UNKNOWN_SYMBOL，若引用实现 LocalQuickFixProvider 则获取 fixes。`registerProblemForReference` 传 `getElement()` 和 `getRangeInElement()`，随后按描述符注册。 |
| `ProblemsHolder.problem(...).register()` | ProblemBuilder 初始 tooltip 等于模板，默认通用类型和空修复列表。highlight、range、tooltip 替换相应值，fix 追加，ModCommandAction 先转为 LocalQuickFix，maybeFix 跳过 null。register 传修复数组和独立提示模板。 |
| `InspectionManagerBase.createProblemDescriptor` | 一个 fix 为 null 时传 null，否则装为单元素数组。通常单点、双端、相对范围、独立提示模板各重载最终 new ProblemDescriptorBase，是否展示 tooltip 默认为类型不等于 INFORMATION。另有显式 showTooltip 版本。双端默认 afterEndOfLine 为假，单点可显式要求行末。 |
| `InspectionManagerEx.createProblemDescriptor` 带 HintAction | 此重载创建 ProblemDescriptorImpl，单点无相对范围、非行末，该构造链默认 showTooltip 为真。hint 留到生成快速修复时追加。 |

`unresolvedReferenceMessage` 优先对 EmptyResolveMessageProvider 的模式用 BundleBase.format 代入 canonicalText。IllegalArgumentException 时记 info 并直接使用原模式。普通引用把 canonicalText 交给 AnalysisBundle 的 `error.cannot.resolve.default.message`。跨视图的重定向会另建描述符，详见[保存路径](local-execution.md)。因此以当前元素文本取代所有模板会丢掉引用模式、参数和重定向来源。

## 构造时校验和保留的状态

`ProblemDescriptorBase.<init>` 先用 filterFixes 处理修复。onTheFly 或输入数组为 null 时原样传给父类，批处理非空数组只留非 null 且 availableInBatchMode 的项，过滤后零项用 EMPTY_ARRAY。不能从 MCP 的批量文件个数推导这个开关。

* 起止元素分别要求有效文件或有效元素。assertPhysical 对非物理元素报错。ExternallyAnnotated 的范围来自 getAnnotationRegion，其余来自 getTextRange。外部注解和二进制文件可缺范围。两端范围存在且起点大于等于终点时，只有两端都是 PsiFile 才免去这里的空元素错误。
* 传了相对范围则检查 proper range 和起点非 PsiBinaryFile。两端有范围时，再校验相对终点不大于终元素结束减起元素开始。超长、起止不同文件等路径有 LOG.error，须保留错误路径，不能假定总会正常返回。
* 用起始文件的 project，缺文件时取起元素的 project。SmartPointerManager 分别保存元素和所属文件，原始起止对象相同时省略尾指针。另存 highlightType、afterEndOfLine、相对范围、onTheFly 和 tooltip 状态。未指定独立提示模板时 getTooltipTemplate 回读描述模板。

## 生成高亮时重新定位

1. `getPsiElement` 读首指针。无尾指针直接返回起元素。存在尾指针且现在两者相同则返回该对象，否则两端都有效时在 38 找公共父节点，任何一端缺失返回 null。这个元素用于抑制、取文件、渲染和判断工具启用。
2. `getTextRange` 独立读当前两端。缺元素或必需的 annotation range 时返回 null。两端对象不同时在 63 对两个区间取 union，跳过相对裁切。对象相同且给了相对范围，先检查相对终点仍在当前长度内，超过就返回 null，否则在 98 执行 cutOut。
3. 103 以后才检查 afterEndOfLine，为真时 123 返回最终结束位置的零长度区间。普通路径直接返回上步区间。`getTextRangeForNavigation` 另把该区间 injectedToHost。生成[局部高亮](local-highlight.md)先取 getTextRange，随后由[注入转换](local-injected.md)按片段拆分。
4. `getLineNumber` 初值 -1。锚点缺失、无效、顶层文件没有文档或范围丢失时返回 -1。98 将范围转到宿主，147 断言起点不大于文档长度，156 查文档零基行并缓存。getLineStartOffset 另读有效元素与顶层文档。MCP 输出的行列另走[文档和最终高亮](lint-entry.md)，不会直接采用这份行号缓存。

## Rivo 对照

对照 `crates/inspect/src/lib.rs` 的 Analyzer、`crates/engine/src/tools/code/inspection.rs` 的结果转换时，需要分别核对产生问题的节点、描述模板所见元素和最终区间。跨元素、外部注解、重定向、相对裁切、行末与注入位置都能让其中两项不同。还需沿具体检查器确认它调用的重载、是否绕过普通 holder、是否重写描述符方法，以及智能指针在编辑后的恢复过程。
