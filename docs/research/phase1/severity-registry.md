# 检查级别怎样注册、变更和筛选

IU-263.8311.190，沿 ApplicationInspectionProfileManager、SeverityRegistrar、HighlightDisplayLevel、HighlightSeverity、注册的 SeveritiesProvider 和 MCP 两端字节码读取。检查执行取 profile 的级别，随后[描述符类型](local-highlight.md)可能改变它，最后才进入[返回过滤](lint-entry.md)。

## 三种比较

* HighlightSeverity.getName 返回 myName，getDisplayName 另走本地化 supplier。equals 要求同一个运行类且 myVal 和 myName 都相同，compareTo 只比较 myVal。部分调用还直接做对象身份判断，例如 LIKE_UNKNOWN_SYMBOL。
* SeverityRegistrar.compare 用当前 orderMap 内的索引差。这个顺序可以由用户配置，也能因插件变动而重建。HighlightDisplayLevel.getName 委托内部 severity.getName。Companion.find(String) 对 NON_SWITCHABLE_ERROR 和 NON_SWITCHABLE_WARNING 走专用常量，否则按名取 LEVEL_MAP，传 null 得 null。find(HighlightSeverity) 按其名称取 LEVEL_MAP。
* `LintMinSeverity.<clinit>` 令 warning、strong_warning、error 分别持有 WEAK_WARNING 200、WARNING 300、ERROR 400。`createLintFileResult` 的过滤 lambda 在 8 至 18 比较 myVal 是否达到阈值。`createLintProblem` 在 66、69 从最终高亮读取 getSeverity().getName()。因此通过最低阈值的 INFO 和 WEAK WARNING 数值相同，返回字符串不同。调整 UI 的注册表次序不会改变这条数值比较。

## 核心键、扩展和覆盖

`SeverityRegistrar.<clinit>` 的核心 LinkedHashMap 按此顺序放入 DO_NOT_SHOW 的名称 INFORMATION 10、CONSIDERATION_ATTRIBUTES 的名称 TEXT ATTRIBUTES 11、SERVER PROBLEM 100、INFO 200、WEAK WARNING 200、WARNING 300、ERROR 400。DO_NOT_SHOW_KEY 这个属性键的字面量不同于级别名。NON_SWITCHABLE 的两个对象覆写 isNonSwitchable，走不自动注册的单参数构造。

`buildStandardSeveritiesState` 在 45、52、57 依次 putAll 核心、registerStandard 的记录和 provider 结果。后写同名覆盖，LinkedHashMap 保留原键位。保留 effectiveTypes 的值序，另取各 type.getSeverity(null) 于 132 按自然顺序稳定排序。对外发布不可变快照。registerStandard 在全局锁内按 name 写入，值改变才重建并在锁外通知。HighlightInfoTypeImpl.equals 对比属性键和 severity。

`ApplicationInspectionProfileManager` 构造时用 false 同步，添加或移除 SeveritiesProvider 时用 true 重新同步。31 用 forEachExtensionSafe 枚举，各实现的 getSeveritiesHighlightInfoTypes 逐个取 severity、名、属性键及可选的惰性图标。先在两个 LinkedHashMap 都删同名键，再加入，故同一批提供器里的重复名移到最后一次出现的位置。下面为同版 XML 里的五个实现及 class 常量，模块实际启用与顺序受部署影响。

| 实现 | 级别及整数 | 属性键 |
|---|---|---|
| SuggestionSeveritiesProvider | SUGGESTION，10 + 10 | SUGGESTION |
| SpellCheckerSeveritiesProvider | TYPO，10 + 5 | TYPO |
| TextProblemSeverities | STYLE_SUGGESTION，TYPO − 1，然后 GRAMMAR_ERROR，TYPO + 1 | TEXT_STYLE_SUGGESTION，GRAMMAR_ERROR。STYLE_ERROR、STYLE_WARNING 是前者的别名，没有额外注册 |
| DebuggerSuggestionSeveritiesProvider | DEBUGGER_SUGGESTION，200 + 1 | DebuggerSuggestionSeverity.TEXT_ATTRIBUTES_KEY 对应 DEBUGGER_SUGGESTION_ATTRIBUTES，回退到弱警告属性 |
| ThinClientSpellCheckerSeveritiesProvider | TYPO，10 + 5 | TYPO，与常规拼写扩展同名 |

41 先同步 HighlightDisplayLevel。Companion 在 LEVEL_LOCK 下保存旧提供名称对应的 level。同名非 provider 对象首次被遮盖时保存 severity、icon 和 outlineIcon。创建缺项或原位更新已有对象。旧表剩余名称从 providedLevelNames 移除，restoreLevel 有备份则原位复原并注册，无备份从 LEVEL_MAP 移除。普通 registerSeverity 也在此锁下按名创建或就地更新。

49 再调用 `SeverityRegistrar.syncProvidedSeverities`。在全局锁内按大小和迭代次序逐项 equals 判断 provider 表是否改变。改变则重建快照，removedNames 为旧有效名称减新有效名称。通知开启并且发生变化才发布标准级别变动。一个同名提供器被另一个取代时不等同于键消失。

## 失效、回退和作用域

* 每个 BaseInspectionProfileManager 持有自己的 SeverityRegistrar。`getSeverityRegistrar(project)` 没有项目时取应用管理器，给定项目时沿项目当前 profile 到它的实际 manager。全局快照和单个管理器的自定义表分开保存。
* 每个 registrar 构造时订阅标准变更。standardSeveritiesChanged 在 15 取已有顺序名称，有则 36 依新标准合并，无则 26 清空索引缓存。清掉 myReadOrder，49 增加修改计数并同步发布 SEVERITIES_CHANGED_TOPIC。getOrderMap 用 AtomicReference 加标准快照的身份比对，未命中在 orderMapLock 内二次检查并重建。
* 仅当 notifyListeners 且 removedNames 非空，应用管理器再读取未处置的开放项目中已创建的项目 profile 服务。分别规范化应用和项目 schemes。前者每个变更向所有这类项目发 fireProfileChanged，后者只通知所属项目，字节码 107、179。
* `InspectionProfileImpl.normalizeRemovedSeverities` 跳过未初始化或无移除项的情况。所有工具默认状态和每个非默认状态都检查。`ToolsImpl.normalizeRemovedSeverity` 在 40 要求名称在移除集合内，50 再要求所属 registrar 已不承认该名，62 才改为 WARNING。仍由自定义表提供的名称保留。有改动再 profileChanged。

## 自定义级别与读写顺序

`SeverityRegistrar.readExternal` 清空私有 myMap 和渲染色表，按各个 info 子元素创建 SeverityBasedTextAttributes。TextAttributes 与 HighlightInfoTypeImpl 从同一元素读取，后者分别重建 HighlightSeverity 和 TextAttributesKey。myName、myVal 经 JDOMExternalizerUtil.readField 取得，缺字段抛 IllegalArgumentException，myVal 按十进制解析，可选 color 按十六进制解析。该段没有把坏数字吞掉。

* readExternal 在 108 逐项 registerSeverity。按名写私有表，有颜色才写颜色，清空顺序索引，70 调 HighlightDisplayLevel.registerSeverity，74 发布变动。unregisterSeverity 的顺序不同，10 先通知，21 才从 myMap 移除，该方法内未清渲染色或重建索引。
* getSeverity 和 getHighlightInfoTypeBySeverity 先查标准表，getTextAttributesBySeverity 与 getCustomSeverityTextAttributes 只查私有表，键分别为 severity 名和属性 externalName。isSeverityValid 接受任一表的键。getSeveritiesCount 直接相加两表大小。
* 默认顺序先复制标准顺序。私有级别先按 name 排好后追加，整表再稳定按 myVal 排。因此同分先有标准项，再有按名排的自定义项。读到的 JDOMExternalizableStringList 只把可解析且存在于默认列表的级别交给 232 的 ensureAllStandardIncluded，空列表直接用默认顺序。
* mergeOrderWithDefault 以默认名建 LinkedHashMap 和下标。按传入顺序逐个 remove，忽略未知和后续重复项。剩余项按默认顺序插入当前结果中第一个默认下标比它大的位置，没有则追加。合并结果与读到的已知项不同才清 myReadOrder。fromList 以 severity 为键生成只读索引，非空表缺键返回 -1，去重后大小不同记录错误。
* writeExternal 按当前顺序写具有私有属性的 info，颜色只取 RGB 低 24 位写十六进制。非空 myReadOrder 原样写回，其余仅当当前顺序不同于默认顺序时按索引重新写名。setOrder 同样补齐已知项，清原始读序并发通知。

## Rust 依赖与差异

`crates/inspect/src/lib.rs` 的 Severity 派生 Ord，由 WeakWarning、DebuggerSuggestion、Warning、Error 四个变体表达先后。minimum 的三个请求值映射在这些离散变体上与 IDEA 阈值的相对次序相符。四项不能单独表达同值不同名的 INFO、低于 200 的提供级别和自定义整数。`crates/inspect/src/profile.rs` 的 Profile::read 对 ERROR、DEBUGGER_SUGGESTION、两种弱警告拼法有显式映射，其他已启用的配置级别默认 Warning。Profile::level 只按 ID 读取已存值，缺项才用调用方的默认级别。另有 Analyzer 的 sort_by_key 和 dedup_by，不能从注册表的比较推出这些操作。仍需沿具体检查追踪使用的级别、描述符覆盖和实际启用状态。
