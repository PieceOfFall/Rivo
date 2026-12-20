# 检查配置的合并与标记

IU-263.8311.190，沿 `InspectionProfileImpl.addTool`、InspectionElementsMerger 和 InspectionElementsMergerBase 对照[实现与名称表](profile-merge-ids.md)。这一步发生在把配置交给 ToolsImpl 以前，键、标记与是否生成配置都会影响随后的级别和启用。

## 查询方向和何时合并

* 当前短名在未消费表里有精确项时，先 remove、clone、展开路径并读取它，不再向下查旧设置。如果没有精确项，且不含 `短名 + "Merged"` 的标记，才查合并器。
* `InspectionElementsMerger.getMerger` 优先并发附加表，否则按 getMergedToolName 取扩展。`InspectionProfileImpl.getMerger` 直接保留 Base 子类，其余仅把目标和来源名代理到一个 Base。`getMergedToolNames(id)` 是反查，只遍历扩展列表，来源数组或额外抑制数组包含 id 均可返回目标。附加表不会在此反向枚举。
* `InspectionProfileEntry.isSuppressedForMerger` 又是第三个方向，先读 getSuppressIds，只有该数组长度为零时才回落到 getSourceToolNames，按 ID 外层、suppressor 内层逐个检测，首次命中即停。不能一律把两个数组求并集。直接抑制的先后和替代 ID 另由调用者处理。

## 基类合并

`merge(Map)` 调用 includeDefaults=false 的重载。后者以两个 LinkedHashMap 分别记录作用域节点和该作用域内已经提及的检查器，enabled 与 enabledByDefault 初值 false，level 初值 null。新根为 inspection_tool。

1. 47 取来源数组。按返回顺序，78 从配置表 getSourceElement。缺项且 includeDefaults 为假时，113 用该来源的 isEnabledByDefault 与累计默认开关取或，再把**累计的**默认开关并入总开关。若级别还为 null，131 用 WARNING。基类 isEnabledByDefault 返回 true。
2. 缺项且 includeDefaults 为真时，95 尝试 writeOldSettings，构造带来源 class、两个默认开关和 WARNING 的节点，忽略 WriteExternalException。已有或构造成功的节点在 151 先 collectContent，再在 163、178 按 Boolean.parseBoolean 分别合并 enabled 和 enabled_by_default。191 仅在 level 仍为 null 时读该节点 level，因而后续首个非 null 项可以补上。
3. collectContent 先 transformElement 得到非 scope 内容的容器，默认即当前目标。逐个克隆直接子元素。名为 scope 时另处理，缺 name 的丢弃，同名作用域首个节点克隆后清内容以保留属性。记录提及的来源，在该作用域目标上再 transformElement，复制这一来源的作用域子项。
4. 205 先检查 writeMergedContent，**基类只看此时目标有没有子元素**。尚未把单独收集的 scope 附上。未通过返回 null。通过才在 216 起写目标 class、累计开关、非 null 的 level 及 enabled_by_default。
5. 逐个作用域按首次出现顺序，在 327 再遍历全部来源。该作用域未提及的来源在 372 回读其旧设置，存在才 transformElement 并复制原根下所有非 scope 子元素。385 才把作用域加到目标。读取成功后由 profile 展开路径、调用 ToolsImpl.readExternal。

## 比较和持久化

`areSettingsMerged` 先比较不补默认值的合并结果，非空且 JDOMUtil.areElementsEqual 即成功。否则再补默认值比较一次。`markSettingsMerged` 只用补全模式，把当前未消费表和空表分别合并，前者非空且与后者不相等才请求标记。`InspectionProfileImpl.markSettingsMerged` 已有同名 Merged 项时不重复写。动态子检查的 MyInspectionElementsMerger 返回空来源数组，比较时要求两个开关都等于子工具默认、级别名等于默认且没有 scope。

## 覆写的具体条件

以下按同版实现的方法体列出改变公共路径的分支，其他实现沿用基类。transformElement 可能在整项、作用域内容和缺省补齐中多次调用。它返回的容器随后仍接收公共逻辑复制的子项。

* **StringOperationCanBeSimplified** 优先返回精确来源配置。缺 RedundantStringOperation 时用嵌套合并器把 StringToString、SubstringZero、ConstantStringIntern 组成旧中间项。嵌套源名单用 Set.of 再转数组，不能假设固定下标，嵌套 writeMergedContent 恒真。反向缺少这三种之一却有中间项时，克隆中间项并改 class 为当前来源名。StringConstructor 没有这个反向路径。
* **命名检查** 将旧项包在 extension 子节点里，name 为来源，enabled 取源属性缺省 false。比较时只做不补默认的合并，若非空且直接比较失败，则让新检查读取合并项，清内容后重新写设置，再比较一次。FieldNamingConvention 对 ConstantWithMutableFieldTypeNamingConvention 单独选源，优先 ConstantNamingConvention 中有 onlyCheckImmutables 且解析为假，再看 StaticVariableNamingConvention 的 checkMutableFinals 为真，否则不取。其余按原键。
* **UseOfConcreteClass、PrivateMemberAccessBetweenOuterAndInnerClass、LoggingConditionDisagreesWithLogLevelStatement** 各自对缺失来源给禁用默认，且允许无子元素的目标。LoggingStatementNotGuardedByLogConditionInspectionMerger 另把旧 flagAllUnguarded 以 false 为缺省写进新检查的 flagUnguardedConstant，再 writeSettings。
* **ConstantOnWrongSideOfComparison** 默认关闭。ConstantOnLHSOfComparison 开启则标记目标 enabled。ConstantOnRHSOfComparison 只有在此前未置 enabled 且自身开启时，才加 myConstantShouldGoLeft=false 并启用。writeMergedContent 检查此时目标的 enabled。MultipleVariablesInDeclaration 也默认关闭，左边对应 MultipleDeclaration，右边对应 MultipleTypedDeclaration，后者满足条件时加 ignoreForLoopDeclarations=false 与 onlyWarnArrayDimensions=true，但没有覆写基类的子元素门槛。
* **ExplicitArrayFilling** 在来源 level 精确等于 WARNING 且 enabled 解析为真时加 mySuggestSetAll=true。IncorrectFormatting 在 Reformat 开启时加 kotlinOnly=true。
* **ConstantValue** 从旧配置读取 DONT_REPORT_TRUE_ASSERT_STATEMENTS、IGNORE_ASSERT_STATEMENTS 和 REPORT_CONSTANT_REFERENCE_VALUES。缺省依次为 false、false、true。Boolean.parseBoolean 后交给新 ConstantValueInspection.writeSettings。
* **DuplicatedCode** 读 Java 子节点的 minSize 文本，toIntOrNull 失败不写，isEnabled 有文本才 Boolean.parseBoolean。生成的 language 节点非空才加 name=Java 并放入 Languages。GlobalSettings 的 restrictedDuplicateScope 属性存在时另复制到目标 GlobalSettings。

## 旧 JavaDoc 同时供给两个目标

`JDOMExternalizerUtil.readField` 和 readOption 顺序找直接子 option 的第一个 name 匹配，分别取 value 属性和该节点。readCustomField 则找以字段名为标签的直接子节点，取其 value 属性。两种读取路径不可互换。

* JavadocDeclarationMerger 创建 JavadocDeclarationInspection。用 custom 读取 IGNORE_DUPLICATED_THROWS_TAGS，常规读取 IGNORE_JAVADOC_PERIOD、IGNORE_POINT_TO_ITSELF、IGNORE_DEPRECATED。仅 Kotlin toBooleanStrictOrNull 成功时才分别写 IGNORE_THROWS_DUPLICATE、IGNORE_PERIOD_PROBLEM、IGNORE_SELF_REFS、IGNORE_DEPRECATED_ELEMENTS。新对象中前两项默认 true，后两项默认 false。myAdditionalJavadocTags 存入 ADDITIONAL_TAGS。最后 writeSettings。
* MissingJavadocMerger 对缺失来源默认禁用，writeMergedContent 恒真。custom IGNORE_ACCESSORS、常规 IGNORE_DEPRECATED 同样做严格布尔转换，默认均 false。PACKAGE_SETTINGS 直接读来源节点，MODULE_SETTINGS 读 MODULE_OPTIONS 的 option 本身。TOP_LEVEL_CLASS、INNER_CLASS、FIELD、METHOD 各读同前缀带 _OPTIONS 的 option 下的 value 子节点。
* `readOptions` 总是先把 ENABLED 设为 false。该节点存在时，用 REQUIRED_TAGS 覆盖非 null 的字段值，ACCESS_JAVADOC_REQUIRED_FOR 若非 null 则精确等于 none 时禁用且 MINIMAL_VISIBILITY 为 public，否则启用且可见度为原字符串。缺少可见度选项仍为禁用。初始 MINIMAL_VISIBILITY 为 public，类的 REQUIRED_TAGS 初值为 `@param`，方法为 `@return@param@throws or @exception`，其他为空串。最后写新检查设置。不能由同一旧 JavaDoc 键推出两个新工具使用相同开关。

## unused 的默认补齐

`UnusedDeclarationInspectionMerger.writeOldSettings` 只在上面的补全模式使用。先让基类写默认属性，UNUSED_SYMBOL 再调用新建 UnusedSymbolLocalInspection.writeSettings。UnusedDeclaration 则调用新建 UnusedDeclarationInspection 继承的 writeUnusedDeclarationSettings。普通缺项路径不创建这两个实例。

* 局部检查对 klass、inner_class、field、method 只写与 public 不同的可见度。parameter 的缺省取决于 REPORT_PARAMETER_FOR_PUBLIC_METHODS，真为 public，假为 private。ignoreAccessors 只在真时写，INNER_CLASS 只在假时写，checkParameterExcludingHierarchy 总会写。然后进入基类的设置序列化。
* 全局检查先写基类设置。getExtensions 取 EntryPointsManagerBase.DEAD_CODE_EP_NAME，逐个 clone，按 displayName 查保留节点并给副本 readExternal，最后按 displayName 忽略大小写排序再 writeExternal。取消重抛，其他异常在取得副本阶段记错误。同版 XML 的六个实现中，Java9ModuleEntryPoint、JavaFxEntryPoint、JUnitEntryPoint、TestNGEntryPoint 和 KotlinJUnitStaticEntryPoint 分别在 ADD_EXPORTED_PACKAGES_AND_SERVICES_TO_ENTRIES、ADD_JAVAFX_TO_ENTRIES、ADD_JUNIT_TO_ENTRIES、ADD_TESTNG_TO_ENTRIES 和 wasSelected 为假时才调用 DefaultJDOMExternalizer 写入，初值均真。DeprecatedEntryPoint 则交给配置存储的 XmlSerializer，DEPRECATED_ENTRY_POINT 初始为真。

## 与 Rivo 的对应

`crates/inspect/src/profile.rs` 的 Profile::read 直接按 class 属性合并进 rules，对 unused、DuplicatedCode 等键有专门的选项读取。`crates/inspect/src/suppression.rs` 另作抑制判断。静态对照需区分 XML 中仍待消费的旧设置、显式新键、Merged 标记、来源配置和抑制别名。此处没有据这些键的数量推定各检查器的实现或项目内的动态扩展状态。
