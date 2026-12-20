# analyze_calls 从请求到树形文本

以 IU-263.8311.190 的 AnalysisToolset、CallHierarchyAnalysisSupportKt、CallHierarchyAnalyzer 和它们的协程状态机为起点。REA 从与[符号入口](symbol-entry.md)相同的 MCP 归档提取实现。下文数字为 JVM 方法内的指令偏移。Kotlin 协程库 SHA-256 前缀为 cecc024d9cd0，层级平台和 Java 实现分别为 8ee1686e0fbe、decc532f5e71。

## 参数、预算和错误边界

1. AnalysisToolset.analyze_calls$default 按掩码依次赋值。depth 为 5，maxChildren 为 50，maxNodes 为 1,000，treePath 为 null，childOffset 为 0，timeout 为 10,000 毫秒。analysisKind 是必填枚举。analyze_calls 在 130 报告活动，144 取项目，255 进入 checkIndexingInProgress。该方法前后各查一次索引状态，部分结果说明通过前缀 `> Note: `、提示正文和两个换行加在结果前。
2. 内层 CallHierarchyAnalysisSupportKt.analyzeCalls 在 105 修剪 symbolFqn。115、121、128 依次检查 depth 非负、maxChildren 正、maxNodes 正。138 将空指针路径换成空列表，145 检查 childOffset 非负。150 构造请求，163 才拒绝空白名称。路径分量不做 trim。校验错误通过 mcpFail 抛出。
3. 208 至 318 将 timeout 从毫秒转为 Duration 并调用 withTimeoutOrNull。DelayKt.toDelayMillis 对正时长向上取整到毫秒，对非正时长返回零。TimeoutKt.withTimeoutOrNull 的 Long 重载对非正值直接返回 null，未进入分析器。正值分支只吞掉属于当前超时协程的 TimeoutCancellationException，外层超时继续抛出。
4. 在预算内，TasksKt.withBackgroundProgress 允许取消。每次新建 CallHierarchyAnalyzer，初始 renderedNodes 为 0，childrenCache 为新的 IdentityHashMap。超时返回 null 后，428、431 组装包含修剪后查询名的普通超时文本，仍经索引提示包装。没有返回已渲染子串的分支。目标缺失、歧义、路径不匹配走 mcpFail，和该超时分支分开。

## 查找与选根

analyze 依次执行取消检查 109、resolveTargetSymbol 128、createHierarchy 176、读操作下构造根节点 238、resolveTreePath 356、renderNode 500、trimEnd 582。根节点使用 baseDescriptor 和固定使用次数 1。目标已经找到、但无法构造可展示的根节点时，298 抛出独立错误。

* [根节点查找](../navigation/call-target.md)记录了名称变体和提供器。复核 resolveTargetPsiElements 时，226、336、491 分别合入限定名、去参数名称、不同于上一步的点号短名结果。末尾按签名拆分结果二选一，655 合入所有者下的同名后代，810 合入精确类型。候选表用 LinkedHashMap，以 PSI 元素为键，重复项按逻辑或合并 matchedInputPattern。只有第 491 处传 false。
* resolveTargetSymbol 在 222 检查取消，274 在读操作中先让语言调用层级提供器挑选目标。无法挑选直接跳过。对目标调用 createCallSymbol$default 时掩码为 6，displayNameOverride 置空，requireCallable 为真。357 的 matchesPlainFqn 成功进入优先集合，否则只有原 matchedInputPattern 为真才进入备用集合。各自按 identityKey 保序去重。602 至 620 在优先集合为空时才取备用集合。零项在 644 报找不到，一项在 685 返回，多项在 671 调 failAmbiguousSymbol，依次列出可读说明及可再次输入的 signature。
* CallSymbol 的 identityKey 是按 fqnCandidates 顺序展开 comparableNameVariants 后的第一项。没有该值才把非空的 filePath 和 signature 用冒号拼接。matchesPlainFqn 是否允许省略参数取决于请求是否含左括号。不要把这个选根身份键沿用到子节点聚合。
* canonicalNamedElement 先保留有可调用展示文本的命名元素，否则依次试导航命名元素、原命名元素、向上直到文件之前的第一个命名元素。isPresentableCallNode 要求有效、非文件、有可取得的包含文件、有非空白名称和展示文本。requireCallable 为真时，长名或展示名中须能从元素名紧跟的左括号读到配平的右括号。valueParameters 按字符计数，嵌套括号改变计数，未配平返回空。

**反编译缺口。** Fernflower 对 CallHierarchyAnalysisSupportKt.displayName 未生成方法体。javap 显示偏移 4、7 先求 NODE_TEXT，15、18 判空白，27、30 改求 LONG_NAME，42、45 再判空白，51、57 取 PsiNamedElement.getName 或空串，72 调 singleLine。safeUsageViewText 分别走 UsageViewUtil.createNodeText 和 getLongName，捕获失败时换为空串。singleLine 将每个 LF、CR 各自替换为空格，再 trim。ambiguityDisplay 仅在规范化长名非空且不同于展示名时追加带括号的长名。

## 建树与两层缓存

1. callHierarchyDataContext 只放 PROJECT 和 PSI_ELEMENT。BrowseHierarchyActionBase.findBestHierarchyProvider 对文件调用 allForLanguageOrAny，其余调用 allForLanguage。选第一个 getTarget 非空的提供器，全都不命中时取列表首项，空列表取空。选根和建树会分别调用，建树不会复用选根时的 getTarget 返回值。
2. createHierarchy 的协程作用域创建父 Disposable，在 readAction 内重新选择提供器、取目标并创建浏览器。可释放浏览器注册到父对象。浏览器须为 HierarchyBrowserBaseEx。INCOMING_CALLS 对应 Caller 类型，OUTGOING_CALLS 对应 Callee 类型。HierarchyBrowserTreeStructureFactory.installScope 按类型寻找 sheet，设置范围为 All，当前 sheet 是 AtomicReference 时也更新它。随后通过反射调用 createHierarchyTreeStructure(type, target)。无提供器、无目标、不暴露树接口、无法创建树、无根描述符分别有独立错误。
3. HierarchyTreeStructure.getChildElements 对非描述符返回空数组。已有缓存直接复用。未命中且描述符有效才 buildChildren，失效时缓存空数组。捕获 IndexNotReadyException 直接返回空数组，这条短路在 setCachedChildren 之前。
4. MCP 层的 children 在 101 以描述符对象身份读取请求内缓存。未命中在 159 调 hierarchyChildren，其读操作在 13 取原始子项，逐项检查取消，只处理 HierarchyNodeDescriptor。86 创建节点，105 合并使用次数。回到 children 后，212 排序，230 将结果写入请求内缓存。内层因索引未就绪返回空数组时，外层仍可缓存本次得到的空列表。
5. createCallNode 先 update 描述符。ReferenceAwareNodeDescriptor 优先用 enclosingElement，再取描述符的 PSI 元素。若 presentation 经 singleLine 后非空则覆盖默认展示名。这里 createCallSymbol 显式传 false，允许字段等没有参数表的节点。无有效符号则跳过。usageCount 只读取 references 列表的正长度，缺失或零返回 1。它没有直接读取描述符内部的显示计数。
6. addUsage 在 LinkedHashMap 中以 **signature** 聚合。MutableCallNode 保留首个节点及描述符，计数从零累加，包括第一次命中。toCallNode 只替换计数。两个内联合成比较器依次比较 displayName、signature，均用 Kotlin compareValues。最终子列表排序后才供路径匹配和分页使用。

## 路径、计数和续页

* resolveTreePath 为空时返回根。每个分量先查取消，再取完整子列表。偏移 352、357 用未缩写的 signature 与输入字符串逐字比较。找不到时在 393 只输出已经消费的路径，未命中分量不加入列表。411 才追加成功的分量。这一步未占渲染节点总数，也未使用 maxChildren 或 childOffset。
* renderNode 在 101 查取消，进入即增加 renderedNodes。初次渲染子树根使用请求的完整 treePath、空前缀和最后一个子项的标志。剩余深度为正才在 210 取子项。深度为零时，无论是否真有子项都显示 `+ `，不读取子项也不显示续页。深度为正且子列表空时省去该标志。
* 394 的元数据依次为大于一才写的使用次数、存在才写的 filePath、必写的 treePath。文件路径优先导航元素所在虚拟文件，取不到才回退原元素，获取过程各自捕获失败。选中的文件无效、相对化后为空白均省略路径。路径字符串与签名数组各自用 Json.Default 编码。元数据用逗号和空格连接并加方括号。
* 选中根的 childOffset 大于零且不小于总数时，470 输出 no more children、路径、原偏移和总数。其余情况在 484、497 先 drop 再 take(maxChildren)。每取下一项前在 571 检查总数，包括已渲染的根与其他层级。到限后在 601 输出剩余数量和当前层的下一偏移。提示行不占总数。
* 子路径追加该节点签名，828 递归时深度减一，偏移重置为零。只有本层最后一个子项且后面没有续页提示时才使用末尾连接符。子前缀的竖线跟随父节点是否为最后一项。1057 在当前批次结束、仍有剩余时也输出续页。最后对整段文本 trimEnd。

## Rust 映射和待查项

| 决策 | 基线代码 | 静态差异或边界 |
|---|---|---|
| 参数及预算 | [Engine](../../../crates/engine/src/lib.rs)、[calls](../../../crates/engine/src/tools/code/navigation.rs) | 通用默认 120,000 毫秒，非正超时在入口拒绝。calls 先取快照，先检查两个正数再检查两个非负数。多个非法参数同时存在时首个错误可能不同 |
| 候选与目标 | [target](../../../crates/classpath/src/calls/selection.rs)、[call_tree](../../../crates/classpath/src/calls/mod.rs) | 以数据库定义选取目标，再按方向建立范围。需要在语言提供器转换之前与之后分别比较身份，保留不可展示、非可调用和歧义分支 |
| 缓存、顺序、循环 | [Builder](../../../crates/java/src/resolve/hierarchy/traversal.rs) | Step.order 从 signature 取显示名，先稳定排序再按签名去重。IDEA 用描述符的展示值，先按签名保留首项再排序。Rust 字符串与 JVM String 的排序单位不同。还须核实语言提供器在哪一层排除递归 |
| 渲染 | [CallOptions 和 CallNode](../../../crates/java/src/resolve/hierarchy/mod.rs) | 四项遍历参数的缺省值相同。Rust 有额外的层数、路径、子项、总数和文本大小保护，生成的节点行总是含文件路径。IDEA 允许省略无效路径。保留资源保护，另行核对返回语义 |

这里核实了工具层的参数、调用、树接口和渲染逻辑。语言树的引用来源、搜索范围、重载与隐藏、覆写与访问限制、字段与构造器、库与注入元素需要继续跟踪到对应实现。有关导航模型、过滤和命名的已有记录见[按名查找](../navigation/choose-by-name.md)与[语言提供器](../navigation/providers.md)。
