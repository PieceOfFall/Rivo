# 局部检查怎样报告多余的抑制

IU-263.8311.190。RedundantSuppression 在[工具清单](inspection-dispatch.tsv)是默认开启、WARNING 的全局工具。LocalInspectionsPass 另经 InspectionRunner 从全局实例造临时的局部工具。这里沿两个 MCP 诊断入口采用的这一条路径，不以批处理 checkFile 的行为代替它。

## 哪些 ID 参与

1. [主回调](local-execution.md)在 LocalInspectionsPass.lambda$collectInformationWithProgress$0 的 88 调 inspect，isOnTheFly 与 addRedundantSuppressions 均为 true。原始工具列表为空时主 pass 不会专为此项启动。InspectionRunner.lambda$inspect$7 内并行处理未成功抛 ProcessCanceledException。成功后，344 的历史统计还受首个上下文是否整文件约束，370 的冗余检查只要求 on-the-fly 及本次允许追加。
2. addRedundantSuppressions 在 47、50 检查读访问与后台线程。遍历 init 中每个 holder 的 getResults，139 读 descriptor 的元素，非 null 且 155 上下文工具判定已抑制时，166 调[登记](suppression-dispatch.md)。在检查本工具的启用状态**之前**就做这一步。此处按上下文包装器重新登记，与增量处理时按报告工具、注入宿主等做的登记共用表。
3. 178 查 HighlightDisplayKey，205 要求当前 profile 在文件上启用，223 拿工具，231 要求非 null。243 取文件语言。findSuppressionDetector 在 13 调 allForLanguage，21 只选首个实现 RedundantSuppressionDetector 的对象。没有额外的 ANY、其他视图合并或逐元素重选。缺键、禁用、无检测器均跳过。
4. 267 建 HashSet，273 遍历传入的 toolWrappers。排除 304 runForWholeFile、315 unfair、325 不适用于文件语言、344 在 profile 反查为 GlobalInspectionToolWrapper 的项。还要求 enabledToolsPredicate **非 null** 且 362 测试为真。主 pass 谓词检查 dumb 条件及工具对原文件的 isSuppressedFor。InspectionToolWrapper.isApplicable 对无语言、空白或 any 放行，否则缓存按语言 ID 与 applyToDialects 计算的可用集合，查文件语言 ID。
5. 377 加 wrapper ID，390 加非 null 备用，401 找合并器，415 加 getSuppressIds。此集合不采用旧工具名回退。普通抑制判定、已使用的登记和此次活跃集合必须分别构造，不能合并成一套 ID 扩展规则。

## 第二个 runner

432 取 RedundantSuppressInspectionBase，454 传 detector、共享的已抑制元素表、活跃 ID 集合与 restrictRange 调 createLocalTool，465 以临时实例建 wrapper。479 此处谓词为空也允许执行。局部工具返回固定短名 RedundantSuppression，isDumbAware 委托 detector。包装器列表只有这一个元素。

533 新 runner 保留文件、限制范围、优先范围、检查注入开关、dumb 状态、进度、profile 与抑制表。on-the-fly 为 true，runner 自己的 ignoreSuppressed 为 false。552 以 WARNING、addRedundantSuppressions=false、原两个回调和空谓词再调 inspect。内层仍有显式的自抑制判断。555 把返回上下文追加进 redundantContexts。外层最终按 init、redundantContexts、injectedContexts 拼接，增量高亮的写入顺序另看[问题转换](local-highlight.md)。

[注入文件](local-injected.md)也有自己的入口。injectedFound 在 314 创建子 runner，检查注入的开关置 false，345 调 inspect 时追加冗余检查又为 true。若来自上述仅含临时工具的 runner，此时传入的空谓词不会给 activeTools 添加成员。该子 runner 不再向内枚举注入文件。

## 访问和高亮

RedundantSuppressInspectionBase$LocalRedundantSuppressionInspection$1.visitElement 在 21 要求限制范围完全包含元素范围，再调用父 visitElement。37 为本元素新建 HashMap，60 调 collectSuppressions。

* 29 问 detector.getSuppressionIds。null 或空串返回 false 且无条目。63 以 `"[, ]"` 的分隔字符拆，依迭代顺序放 ArrayList，没有 Java 显式匹配时逐段的 trim。90 查是否有忽略大小写的 ALL。IGNORE_ALL 是初始 false 的实例字段，写配置时仅 true 调用父写出。打开且遇 ALL 时不存条目，直接 false。否则 190 存入并返回是否包含 ALL。已有条目时只追加未见 ID，首次存储保留列表内重复。局部访问每次用新表，所以有 ALL 的两种设置都不会在这次遍历报告其余项，但退出路径不同。
* 71 在未整体抑制时读当前元素对应列表。每个 ID 在 124 须精确存在于 activeTools，145 取其已使用位置集合。153 私有 isSuppressedFor 在集合存在时逐个问 detector.isSuppressionFor(声明元素, 问题位置, ID)。有任何命中就略过。164 用临时 RedundantSuppression 工具经 SuppressionUtil.inspectionResultSuppressed 再查这个问题本身能否被抑制。
* 180 计算相对范围，null 不报。205 取 inspection.redundant.suppression.description 文本，223 建移除该 ID 的修复，229 以原元素、范围、文本和单个修复登记。RedundantSuppressionDetector 默认范围对文本做忽略大小写搜索，只有索引 **大于 0** 才返回 ID 子段，未找到或位于首字符给整个文本。

## 两个检测器

[语言注册表](suppressors.tsv)按 XML 中的 extensions 节点核验 30 项，29 个不同类，另检查了 MarkdownSuppressionProvider 的 DefaultXmlSuppressionProvider 和 XmlSuppressionProvider 父链。只有 Java 和 Kotlin 两个实现还实现 RedundantSuppressionDetector。表中 isSuppressedForCalls 为各实现签名 (PsiElement, String) 的调用偏移与目标，略去参数空值保护。全部注册不代表会在同一项目加载。

* [Java](java-suppression.md) 需要从问题位置重新定位对该 ID 实际生效的注释或注解，再查声明元素是否为它的祖先。取范围也会优先回到对应注解。字段上的 Lombok 抑制器本身不实现 detector。
* KotlinInspectionSuppressor.suppressionIds 要求 KtAnnotated，KotlinPsiHeuristics.findSuppressAnnotation 使用 FqNames.suppress 的短名及当前文件同一全名的导入别名。未限制使用位置目标。按注解列表取首个短名匹配者，遍历它的值参数，112 调 getStringValue。只接受 KtStringTemplateExpression 且 52 singleOrNull 得到唯一 KtLiteralStringTemplateEntry，96 取文本。忽略其余表达式。非空列表以逗号合并，空给 null。
* kotlin.fir.xml 的应用服务是 KotlinK2SuppressionChecker。常规抑制在 25 含自身枚举 KtAnnotated 祖先，72 用上述提取器，160、205 把列表和查询名分别按 Locale.ROOT 转小写，214 做 contains，没有单独的 ALL 分支。服务取不到抛 RuntimeException。冗余反查则只判同一元素或祖先关系，使用已按 ID 分组的位置。Kotlin 范围需 KtAnnotated、能找到抑制注解及其中忽略大小写的 ID，允许索引零。注解内子段按注解相对声明起点右移，缺失给 null。

Rust `76d1a4b` 对照 `crates/inspect/src/suppression.rs`、`profile.rs` 与 `lib.rs`。当前的区间覆盖布尔值没有携带本步骤所需的来源对象、已被抑制的问题位置和活跃包装器。仅能排除显式抑制的问题不能证明多余的抑制也能报告。本次未运行诊断。
