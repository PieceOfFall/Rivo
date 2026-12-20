# 外部注解如何进入两个诊断入口

IU-263.8311.190。[ExternalToolPass](external-execution.md) 在 apply 时使用 AnnotationHolderImpl，结束时直接构造 HighlightInfo。以下偏移均在各自方法内。

## 生成注解

* applyExternalAnnotatorWithContext 在 14 设置当前 PSI 根，27 调 apply。newAnnotation 与 newSilentAnnotation 都用当前元素、注解器、严重度和消息构造 B，silent 的消息为 null。构造时把 builder 加入未完成集合。range 重复设置报 IllegalStateException，范围不在当前元素之内报与当前注解器类关联的 PluginException，两个错误分支先 markNotAbandoned。
* create 调 doCreate，已经创建时在 13 抛 IllegalStateException。未指定范围就用整个当前元素。有消息而无 tooltip 时转义消息并包入 HTML。100 构造 Annotation。默认 highlightType 为 GENERIC_ERROR_OR_WARNING。按有无分别设置类型、属性键、强制属性、问题组、沟槽图标、文件级和行末标记。
* FixB.registerFix 把本对象追加到 builder 的有序修复列表。创建时修复范围未给则用注解范围。batch 为真只登记批量修复，universal 为真则两边都登记，其他只登记常规修复。懒修复另存。407 把注解追加到 holder，416 从未完成的 builder 集合移除。外部 apply 的入口自身没有调用 assertAllAnnotationsCreated。

## 类型、归属与消息

ExternalToolPass.lambda$doFinish$1 在 9 调 HighlightInfo.fromAnnotation(ExternalAnnotator, Annotation, Document)。28 对注解器取 getClass，转到以 Class 为参数的重载，batchMode=false。此处无论 MCP 用单文件还是批处理，均选择 133 getQuickFixes，非空列表以每个修复的 key 或兜底 Annotator 生成 IntentionActionDescriptor，163 注册并更新 OffsetStore。

* 69 convertType 对 LIKE_UNUSED_SYMBOL、LIKE_UNKNOWN_SYMBOL、LIKE_DEPRECATED、LIKE_MARKED_FOR_REMOVAL、POSSIBLE_PROBLEM 分别给 UNUSED_SYMBOL、WRONG_REF、DEPRECATED、MARKED_FOR_REMOVAL、POSSIBLE_PROBLEM。其他按严重度对象匹配 ERROR、WARNING、INFO、WEAK_WARNING、GENERIC_SERVER_ERROR_OR_WARNING 或回退 INFORMATION。诊断保存的 severity 仍是原值。
* Annotation.getTextAttributes 优先显式键。通用类型按 ERROR、WARNING、WEAK_WARNING 选相应键。GENERIC_ERROR、LIKE_DEPRECATED、LIKE_UNUSED_SYMBOL、LIKE_UNKNOWN_SYMBOL 与 ERROR 分别用错误、过时、未用、错误引用键。其余给 NO_HIGHLIGHTING。有强制属性或键为 NO_HIGHLIGHTING 时不传强制键。
* 116 构造 HighlightInfo，负起点或起点大于终点抛 IllegalArgumentException。保存原始起止、消息、严重度、问题组、图标与懒修复，行末和文件级位分别为 2、4，导航偏移 0，初始组号 -6，toolId 为上述 **Class 对象**。tooltip 去 HTML 外壳并将非空描述的转义文本替换为 NUL 占位符，读 tooltip 时再复原。getDescription 直接返回消息。
* 这里没有调用 HighlightInfo.Builder 过滤链。getInspectionToolId 的 6 是 String 类型检查，Class 分支返回 null。配对检查名称、修复动作上的显示键和 ExternalSourceProblemGroup.getExternalCheckName 均未在此转成字符串 toolId。

## 显示副本和返回列表

1. BackgroundUpdateHighlightersUtil.setHighlightersInRange 先考虑回收同组旧高亮。位于限制范围内，或旧高亮与范围都结束于文档末尾，且原 highlighter 仍存在时才交给 recycler。lambda$setHighlightersInRange$0 在 36 调 UpdateHighlightersUtil$HighlightInfoPostFilters.applyPostFilter，逐项按项目的 com.intellij.highlightInfoPostFilter 过滤，**新建 ArrayList**。本包静态声明中没有该后置过滤器实现，不能把 daemon.highlightInfoFilter 的 12 个实现算进来。
2. 46 对副本 quickSort。BY_ACTUAL_START_OFFSET_NO_DUPS 按实际起点、终点升序，严重度倒序，之后比较类型、图标、强制属性、强制属性键的字符串、描述，最后比 System.identityHashCode。名称中的 NO_DUPS 不代表删除重复。原始 stream.toList 的成员顺序保持不变。
3. 99 调 SweepProcessor.sweep，以 endOffset 最小堆保留活动区间。先弹出 end 小于等于本次 start 的段，再用尚在活动的区间处理新起点，再入堆。检测到当前起点小于堆首段起点时抛 IllegalStateException。回调在终点直接通过，文件级项另列，普通项要求位于限制范围且未被覆盖。
4. isWarningCoveredByError 仅检查不严重者。严重以 SeverityRegistrar.compare(ERROR, severity) 小于等于零或 SYMBOL_TYPE_SEVERITY 判断。覆盖方要完整包住原始区间、是严重项且不能是 SYMBOL_TYPE_SEVERITY，被覆盖项不能有 gutter 图标。因此编辑器可隐藏问题，doFinish 仍保存原列表。
5. createOrReuseHighlighterFor 在 105 归一化显示范围。超出文档截断，非行末的空段若在文档末尾放弃，否则终点加一。125 写组号，131 算图层，209 尝试按范围、图层和描述复用。关联高亮时更新 OffsetStore，不重写原始 startOffset 或 toolId。getStartOffset 经过 getActualStartOffset，优先有效的 RangeHighlighter，否则用原值。

**MCP 读取的是字段。** 同版本 lintSupport 的 createLintProblem 在 2 和 54 直接 getfield HighlightInfo.startOffset，5、13、21 分别读行号与行界，39 取文本，66 至 84 读取严重度名称、检查 ID 和描述。没有调用 getActualStartOffset。单文件的去 ID 另见[请求处理](lint-entry.md)。

Rust `76d1a4b` 的 `crates/inspect/src/lib.rs` 和 `crates/engine/src/tools/code/inspection.rs` 需保留诊断原位置与显示范围、可空字符串来源及生产顺序。把显示阶段的排序和遮盖直接作用于 MCP 响应会改变成员和顺序。此处没有实测 UI 或外部进程。
