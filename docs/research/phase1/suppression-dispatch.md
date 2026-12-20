# 局部检查的抑制分派与名称

IU-263.8311.190，静态核对 [普通文件](local-highlight.md)和[注入文件](local-injected.md)的诊断过滤。下文数字为方法内 JVM 偏移。[逐声明表](suppression-ids.tsv)与[分派清单](inspection-dispatch.tsv)按 shortName、kind、implementation 联合键互查，两边均为 2308 个唯一键。扩展注册顺序、当前 profile 以及全局工具实际提供的[局部实例](global-local.md)还决定哪段实现会执行。

## 用什么名称

1. InspectionEP.getShortName 优先显式 shortName，否则取实现名的短名，顺次裁掉结尾 Inspection 和 InspectionBase。缺失实现导致 IllegalArgumentException。LocalInspectionEP 的主 ID 字段绑定的是 XML `suppressId`，有 291 项给出该属性，另有 23 项提供 `alternativeId`。不能把同名空间的普通 `id` 属性直接写入抑制表。LocalInspectionToolWrapper 有 EP 时从 EP 取这两个值，缺 EP 才问实例。
2. EP.instantiateTool 安装 nameProvider。LocalInspectionTool.getSuppressId 最终调用 getID，默认优先 LocalDefaultNameProvider 的 defaultID，缺省用工具短名。GlobalInspectionTool.getSuppressId 落到 InspectionProfileEntry.getShortName。工具可能覆写短名或 ID。表中 epId、epAlt 使用声明含默认值，toolShortName、toolId、toolAlt 使用装载该 EP 的实例方法。`-` 表示无备用，`?` 表示继承链缺项。
3. 用各 class 的方法描述符查找首个实例实现，检查返回常量、委托和名称运算。1999 条局部声明走默认，189 条为字面量，57 条 SqlInspectionBase 和 6 条 MongoJSInspectionBase 裁剪父层 ID，56 条全局使用短名。短名另核对了常量、上述 SQL 两族直接取类短名、BaseInspection 与 BaseGlobalInspection 裁剪并缓存、JSInspection 在嵌套类时向父类找再裁剪、HtmlRequiredSummaryAttributeInspection 转父实现。PyVulnerableApiCodeInspection 的父类在本包不全，保留未知。
4. 其余 2307 条的短名、主 ID 与声明含默认值逐项相同。全表有 **284** 条声明的主 ID 与 shortName 不同。备用 ID 覆写涉及 13 个 getter、17 个声明。实例与声明比对只出现一处不等，**全局** `unused` 的 UnusedDeclarationInspection.getAlternativeID 给 `UnusedParameters`，声明没有给备用。此处不把全局实例的值直接赋给局部工具。动态组、手工 new 和包装工具要从其实际调用点另算。

## 先选语言，再试 ID

InspectionProfileEntry.getSuppressors 在 10 取文件。没有文件时 21 确保元素有效后返回空，38 校验已有文件。59 取元素语言 allForLanguageOrAny，65 取视图基础语言。

* TemplateLanguageFileViewProvider 在 88 以基础语言的 allForLanguage 建 LinkedHashSet，97 按视图的语言迭代次序逐个加各自 allForLanguage，154 最后加元素语言含 ANY 的结果，171 做 dumb 过滤。
* 普通视图在 187 判断元素语言是否 isKindOf 基础语言。不属于时，209 先加基础语言再加元素含 ANY，239 过滤。属于时 263 直接过滤元素列表，空或单项特化返回，其他保留列表。
* LanguageExtension.allForLanguage 以语言缓存 allCacheKey，按当前语言再逐级 getBaseLanguage 累加 forKey，OrAny 在语言本身并非 ANY 时附加 ANY。buildExtensions 还考虑 LanguageUtil.matchingMetaLanguages。UastMetaLanguage 的匹配来自 UastLanguagePlugin 声明的 language 集合。KeyedExtensionCollector 先显式注册再按 EP 次序过滤多键，不由集合哈希顺序排序。非法键抛出的 IllegalStateException 被记录并略过。
* DumbService.filterByDumbAwareness 及 Companion 在非 dumb 时直接返回列表。dumb 时若项目不属于 LightEditCompatible 且 `ide.dumb.mode.check.awareness` 未开启也直接返回。需要检查时考虑 PossiblyDumbAware.isDumbAware，缺省看 DumbAware。具体插件是否已载入仍取决于环境。

空集合直接 false。有候选时，isSuppressedFor 的集合重载在 17 取主 ID，56 对**每个抑制器**调用 isSuppressed。后者 30 先问主 ID，失败后 41 取备用，仅非 null 且 54 与主 ID 不等才在 64 再问该抑制器。任一 true 立即返回。全部落空才在 71 按工具短名取[合并规则](profile-merge-ids.md)。85 进入 isSuppressedForMerger，25 先取 getSuppressIds，仅数组长度为零才在 39 改取 getSourceToolNames。先循环旧 ID，再循环抑制器，105 按对查询。全失败返回 false。

## 工具自身的例外

2209 局部、55 全局直接使用通用 isSuppressedFor(PsiElement)。43 条覆写分为九种，另有上文缺父类的一条。

| 实现 | 入口行为 |
|---|---|
| CssApiBaseInspection，28 | 样式语言下任一 CssInspectionFilter.isSupported 拒绝该类与元素就抑制，其余走父实现 |
| CssUnusedSymbolInspection，1 全局 | 交给 myLocal |
| GrazieSpellCheckingInspection，1 | 可抑制的拼写策略用元素和短名自行判断，否则走父实现 |
| TryWithIdenticalCatchesInspection，1 | catch 节有参数先用参数问父实现，未命中再用原元素 |
| SuppressionAnnotationInspection，1 | 直接 false |
| WebpackConfigHighlightingInspection，1 | 父实现为真即停止，否则在文件存在时再查 isFileNameToSkip |
| RELAX NG BaseInspection，1 | 非 RncFile 走父实现，其余先含自身找 RncDefine 查 isSuppressedAt，再从定义向上找 RncGrammar |
| XPathInspection，5 | 交给文件 ContextProvider 的 QuickFixFactory，传元素与本工具 |
| XsltInspection，4 | 委托 InspectionUtil.isSuppressed |

## 登记与消费

普通文件由报告工具在过滤点判断，命中后按 wrapper 的主 ID 和非 null 的备用登记。注入检查的 InspectionRunner.registerSuppressedElements 在 19 取包装主 ID，49 取备用，排除 null 及与主 ID 相同者，再在 98 找合并规则并在 110 遍历 getSuppressIds。这一步没有 getSourceToolNames 回退。按键 computeIfAbsent 后加入元素集合。抑制判定尝试过的名称与后续查找已用抑制的键可以不同。

Rust `76d1a4b` 的 `crates/inspect/src/suppression.rs` 中 ids 只有几组静态映射，matches 另列 ConstantConditions 和 unused 的个案。Scopes.covers_byte 只接收位置和单个 ID。需分别核对实际报告工具、wrapper、语言和合并条件，不能用表中的短名替换所有调用。各框架内部过滤、动态工具及冗余抑制消费另追。本表只证明静态绑定。
