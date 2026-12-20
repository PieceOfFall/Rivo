# 同一条问题的三个名称和最终高亮

IU-263.8311.190，沿 `LocalInspectionsPass.createHighlightsForDescriptor` 两个重载、`ProblemDescriptorUtil`、`HighlightInfoType`、`HighlightSeverity` 与 `lintSupport.createLintProblem`。以下数字为 JVM 方法内部字节偏移，等级数值单独注明。调度见[本地执行](local-execution.md)。

## 原始检查、报告工具、问题组

1. 外层要求后台线程。在 41 保存**原始包装器**的 shortName。64 若描述符实现 ProblemDescriptorWithReporterName，取 reportingToolShortName，在 76 按当前锚点向 profile 找 LocalInspectionToolWrapper。找到就改用该**报告工具**。缺失时 LOG.error，若记录调用返回则保留原 wrapper。
2. 开启忽略已抑制项且 151 当前报告工具 isSuppressedFor(psiElement) 为真时，在 170 注册被抑制元素并停止。registerSuppressedElements 对工具 ID 及任何非 null 的 alternativeID 分别 computeIfAbsent 创建 HashSet 后添加元素。此处没有把合并检查的旧 ID 也插入。与访问器结束时那次抑制记录分开看。
3. 未被抑制则取锚点所在文件，183 取当前报告工具的 displayKey。缺键报错，不进后续转换。240 从 profileWrapper 读取这个键在锚点文件上的 getErrorLevel(...).getSeverity，261 把级别和原始短名一并交给内层。
4. 内层 84 从 profile manager 取 registrar，97 按下表决定 level，107、114 渲染并取[描述](local-message.md)。123、137 读 **ProblemGroup 的 problemName**，只要非 null 就采用，否则 159 用当前报告工具短名。166 用该名重新 find HighlightDisplayKey，185 再要求此键在锚点文件启用。没有再拿这个组名替换上一步查到的 profile 级别。
5. 202 建 `LocalInspectionsPass$InspectionHighlightInfoType`，固定 level.getSeverity(element) 与 level.getAttributesKey()，isInspectionHighlightInfoType 返回真。提示链接和修复注册用第 4 步选中的名字，写回 toolId 仍用第 1 步保存的短名。

## 由描述符决定的实际等级

`highlightTypeFromDescriptor` 取 getHighlightType，`getHighlightInfoType` 在 35 分派。下表的“保留”指保留传入的 profile severity。“查表”指调用 SeverityRegistrar.getHighlightInfoTypeBySeverity。

| ProblemHighlightType | 位置 | 级别和属性 |
|---|---:|---|
| GENERIC_ERROR_OR_WARNING | 108 | 查表 |
| LIKE_DEPRECATED | 119 | 保留，取 DEPRECATED 的属性键 |
| LIKE_MARKED_FOR_REMOVAL | 138 | 保留，取 MARKED_FOR_REMOVAL 的属性键 |
| LIKE_UNKNOWN_SYMBOL | 156 / 182 / 201 | 与 ERROR 对象同一时保留并用 WRONG_REF 键，与 WARNING 对象同一时保留 300 并用 WEAK_WARNING_ATTRIBUTES，其他查表 |
| LIKE_UNUSED_SYMBOL | 212 | 保留，取 UNUSED_SYMBOL 的键 |
| INFO | 226 | INFO，200 |
| WEAK_WARNING | 232 | WEAK WARNING，200 |
| WARNING | 238 | WARNING，300 |
| ERROR | 244 | WRONG_REF 类型，ERROR 400 |
| GENERIC_ERROR | 250 | ERROR 类型，ERROR 400 |
| INFORMATION | 256 | INFORMATION，10 |
| POSSIBLE_PROBLEM | 262 | SYMBOL_TYPE_SEVERITY，8，NO_HIGHLIGHTING |

通用查表先找[标准 severity 名](severity-registry.md)，找不到且对象为 INFORMATION 时给 INFORMATION，余下按名找自定义 severity，缺失默认 WARNING。固定类型直接取常量。INFO 与 WEAK WARNING 的整数相同，序列化名称仍有区别。

## 样式、修复和位置

* 先判断是否展示 tooltip，随后 `getQuickFixes` 在 39 读数组，按序处理，遇 null 项抛 IllegalStateException，110 用 QuickFixWrapper.wrap(descriptor,k) 包装。143 从 ProblemDescriptorImpl 取可选 HintAction 并追加。已有修复、提示动作或强制样式时无需空动作。其余情况在 202 按 `(descriptor.getTextRange(),key.getShortName())` 加入本次 pass 的同步集合，只在首次成功时于 244 加 EmptyIntentionAction。这个集合限制的是空动作，不能用于丢弃重复问题。
* 326 调 `highlightInfoFromDescriptor`，71 从 ProblemDescriptorBase 取[当前绝对范围](local-descriptor.md)，无范围就退出。锚点是 PsiFile 且范围与整个文件范围相等才设文件级。127 先取强制属性键。GENERIC_ERROR_OR_WARNING 且缺键时 165 以当前问题键的 shortName 和 **pass 自己的文件**取 profile.getEditorAttributes。
* 属性键、配色方案均存在且 severity.name 与键 externalName 不同才在 212 经配色取属性。其他情况 202 由 registrar 按严重度取。键存在且属性为 null 或空时 241 继续找自定义样式。HighlightInfoB.range 的三参数版本直接使用传入的绝对起止。填普通描述、实际级别、group -6 和可选 escapedToolTip。当级别 equals INFORMATION、属性与提示均为 null 且有修复时给 NONEMPTY_TEXT_ATTRIBUTES 占位。349、364 依次设置可用的键与属性，最后传递行末、文件级和 problemGroup。
* registerQuickFixes 用问题名重新找键，依次把动作、空 options、键显示名、空修复范围及键交给 builder。随后用锚点和 psiFile 各自的顶层文件取 base language PSI，比较对象身份，冲突记 PluginException.logPluginError。是否进入注入分支同时取决于 pass 的 inspectInjectedPsi 和该文件 provider 为 InjectedFileViewProvider。

## 交付

483 调 builder.create，先经过[高亮过滤](general-highlighting.md)。非 null 时 501 调 `UpdateHighlightersUtil$HighlightInfoPostFilters.accept` 逐个检查项目级 highlightInfoPostFilter，同版静态 XML 未见该后置扩展的实现。通过后 512 设原始 shortName，519 设 group -6。注入文件要有文档才在 556 做[宿主映射](local-injected.md)，映射出的对象复制原 info 的 toolId。普通结果 566 回调。

`lintSupport.createLintProblem` 的 2、54 读原始 startOffset，66、69 取实际严重度名称，80 取 getInspectionToolId，84 取 description。`HighlightInfo.getInspectionToolId` 在 6 检查 toolId 是 String 才返回，否则为 null。另见[请求过滤和排序](lint-entry.md)。

Rivo 需在 `crates/inspect/src/lib.rs` 的检查结果、`crates/inspect/src/profile.rs` 的级别、`crates/inspect/src/suppression.rs` 的抑制及 `crates/engine/src/tools/code/inspection.rs` 的输出之间分别辨认上述身份。待追的分支包括 profile 生效状态、各抑制器、各检查提供的实际类型和指向的报告工具、普通高亮过滤器内部条件。静态存在这些重载不能证明某个检查一定使用它们。
