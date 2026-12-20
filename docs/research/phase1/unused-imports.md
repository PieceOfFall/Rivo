# 未用导入由哪段代码产生

IU-263.8311.190 的主高亮从 [HighlightVisitorImpl](java-dispatch.md) 进入。每个 JVM 指令偏移相对于所列方法。这里的“已使用”是解析过程登记的 import 语句集合，与最终是否显示问题分开计算。

## 入口和启用

`HighlightVisitorImpl.analyze` 的整文件分支先在 61 执行节点遍历，66 检查取消，有文档才在 81 构造 `UnusedImportsVisitor`、85 调 `collectHighlights`。构造器在后台读操作中创建 State，此时就已调用 `LocalRefUseInfo.forFile`，早于检查键和启用判定。

* `collectHighlights` 在 18 取 `UNUSED_IMPORT` 显示键，57 检查启用，还要求有 Java import 列表。`isToolEnabled` 读项目 profile 并应用文件自定义 wrapper，要求 Java 文件、该文件启用此项、`shouldInspect` 且没有只做 essential。第一次判定失败，`isUnusedImportEnabled` 还会遍历 `ImplicitUsageProvider`，仅查同时实现 `UnusedImportProvider` 的项。同版 55 个静态实现以及发行包 class 中的接口引用均未发现此额外实现。外装插件仍可改变结果。
* `UNUSED_IMPORT` 和 `MISSORTED_IMPORTS` 的 Java 声明默认分别为 WARNING、INFORMATION，均启用。后者在 `processImports` 内次级检查，前者不进入这个方法时后者也不会经此路径输出。文件 profile 可覆盖默认级别。
* 同名的 `UnusedImportInspection` 和 `MissortedImportsInspection` 都继承 `GlobalSimpleInspectionTool`。虽然 `worksInBatchModeOnly` 返回 false，`LocalInspectionsPass.getInspectionTools` 在 186 对全局工具调用 `getSharedLocalInspectionToolWrapper`。该方法在 7 询问 shared local tool，若无则 44 返回 null。上述实现和其直接基类都没有覆盖 `GlobalInspectionTool.getSharedLocalInspectionTool` 的空返回。因此不能再把这两个 `checkFile` 当作主检查的另一组本地生产者。全局检查另走 `ImportsAreUsedVisitor`、`multiResolve(false)` 等条件，导入排序的起始索引也不同。

## 引用、导入、声明三个集合

`LocalRefUseInfo.forFile` 对编译文件使用 EMPTY_INFO。其他文件在传入的 PSI 根上调用 `CachedValuesManager.getCachedValue`，`lambda$forFile$0` 在 15 取 view provider 的所有文件，47 将同一个 Builder 传给每个文件的 `accept`，56 构造结果，67 登记 `PsiModificationTracker.MODIFICATION_COUNT`。这一步使用自己的 Java 递归遍历器，无需复用普通高亮的父节点跳过集合。

| 产物 | 登记条件 | 读取方 |
|---|---|---|
| 本地引用 MultiMap | 目标所在文件转到导航元素后，view provider 与当前文件相等。以目标的导航元素为键。方法和类内部对自身的引用通过祖先条件排除。 | `isReferenced` 等，另查递归参数和仅用于内部导入的类。 |
| 已使用声明的 PsiAnchor 集合 | new 与枚举常量解析出的构造器，无显式 this/super 时推得的父构造器，方法引用对应的形参，以及受支持的注入引用等。 | `isReferenced` 等的另一来源。 |
| 已使用 import 语句集合 | 下面的 `registerReference` 依据候选上下文或潜在导入登记。与是否是本地引用无关。 | `isRedundant` 在 14 调 `Set.contains` 后取反。 |

普通类型引用排除 `PsiImportStaticReferenceElement`，引用表达式有自己的访问方法。`resolveOptimised` 使用 [Java 访问器](java-dispatch.md)同样的唯一候选分支。索引未就绪返回 null 时不登记。方法引用另用 `advancedResolve(true)`，注解名值对可生成包装解析结果。字符串字面量、注释可枚举注入 PSI，按 `InjectedLanguageJavaReferenceSupplier` 的语言声明选择，静态扩展 XML 中未找到对应提供项。字面量自身的 `PsiMemberReference` 另行解析。ServerPageFile 的一般节点也会检查 Java 引用，使用 `advancedResolve(false)`。

## registerReference 的分支次序

以下为 `LocalRefUseInfo.Builder.registerReference`，先执行本地引用登记，再看[候选保留的文件上下文](import-scope.md)。后续各分支互斥。

1. 103 取 `getCurrentFileResolveScope`。是 import 语句则 128 直接记录，到 434 结束。这里问的是本次解析选择的语句。
2. 无直接来源，且 Java 代码引用的父节点是方法调用，目标却是局部变量、字段或形参时，159 调 `getPotentialImports(ref, false)`，逐条登记后结束。
3. 目标为空且为 Java 引用，223 调 `multiResolve(true)`。若候选非空，按候选次序取第一项上下文为 import 的结果，289 登记后跳出。即使有多个候选也不把所有语句都标为使用。有候选而无语句上下文时不退到下一条。
4. 只有候选数组为空且为 Java 代码引用，才在 319 调省略第二参数的 `getPotentialImports`，登记其全部结果。
5. 其余情况下，若目标是变量但语法位置也允许类引用，385 确认后在 393 查潜在导入。

`IncompleteModelUtil.getPotentialImports` 的单参数重载传 true。它排除直接位于 import 下的引用和带限定符的引用，要求所在文件是 Java 文件。默认跳过目标类可解析的静态导入，传 false 会保留这些候选。非星号导入还要求自身引用存在、名字相同且导入引用自身未解析。最终只在位置可能为类名或语句是静态导入时接受。`canBeClassReference` 对方法调用的直接子节点返回 false，对非表达式返回 true。表达式必须是外层引用的限定符，或处在表达式语句且下一兄弟是错误元素。此函数名称里虽有 IncompleteModel，调用点没有统一要求工程处于未完成状态。

## 从语句集合到诊断

`getRedundantImports` 按 `getAllImportStatements` 原次序逐条检查取消，80 和 93 分别排除外来文件的 import 及有错误子项的语句。109 进入 `isRedundantImport`。

* 先查已使用集合。已登记且非静态时还有同包检查。目标为包就与本文件包名比较。单项导入的目标若为类，则仅在类全名等于本包名、点及类短名时判冗余。该条件不会把包下所有嵌套类一并视为同包顶层类。
* 模块导入还有策略覆盖。当初判冗余、配置不删除未用模块导入且语句还在 `ImportUtils.optimizeModuleImports` 的保留列表中时，按非冗余处理。一个模块若被其他模块覆盖、不在保留列表中，则即使初判已用也算冗余。
* `optimizeModuleImports` 在 PSI 文件上按全局 PSI 修改计数缓存。先令结果包含所有显式模块导入，逐条扫描隐式与显式合并的模块列表。跳过已标删除的覆盖者及同一个语句对象。两边都解析成功且覆盖者的传递集合含当前模块时，标记当前项。最后按集合移除。相同模块多次导入时，跳过已标删除者这一步直接影响保留哪项。
* `JavaResolveUtil.getAllTransitiveModulesIncludeCurrent` 按模块缓存，依赖模块描述符和项目根两种修改计数，结果手动加入当前模块。`JavaCodeServerCore.xml` 覆盖基础服务为 `JavaPsiModuleUtil.Helper`。`RequiresGraph.collectDependencies` 先转物理模块，按访问集合去重，仅在图中的边具有 transitive 标记时递归。标记键使用依赖模块名、斜线和导出模块名。构图时补出的隐式 java.base 边不会自动获得 transitive 标记。常规图按项目及上述两个计数缓存，alternative resolve 分支在可靠数据模式下另建图。
* 非冗余的语句才在 139 查布局项。`ImportHelperBase.findEntryIndex` 对模块找专用项，缺失引用返回 -1。星号用引用的规范文本，普通单项去掉末名。结合是否单独排列静态项，按 `PackageEntry` 的完整包名或允许的点边界子包匹配，优先不含子包的项及更具体的包路径。无静态兜底项时可用普通兜底项。当前索引初始 -1，发现比前一次更小才设 `requiresFix`，没有在这里逐字符比较名称。
* 冗余语句按原次序在 `registerRedundantImports` 处理。`IMPORTS_FROM_TEMPLATE` 按完整语句文本判断预定义导入，决定消息。使用当前 profile 的样式和级别，218 把范围设到整个 import 语句。普通冗余项也会将 `requiresFix` 置真。最后排序检查若启用且需要修复，追加针对整个 import 列表的高亮。它的 builder 没有在该调用点显式设置描述。`collectHighlights` 顺次创建并交给 holder。出现 ERROR 时更新文件错误标志，需要修复时登记 daemon 完成回调。

## 为什么检查 ID 可以为空

`registerRedundantImports` 给 `ExternalSourceProblemGroup.getExternalCheckName` 的值为 `UNUSED_IMPORT`。`HighlightVisitorRunner.reportOutOfRunVisitorInfos` 在 61 取得访问器的类，102 把这个 **Class 对象**写入 `HighlightInfo.toolId`。`HighlightInfo.getInspectionToolId` 在 6 判断是否 String，不满足时 21 返回 null。`getExternalSourceId` 是另一个方法。`LintFilesAnalysisSupportKt.createLintProblem` 在 80 调前者，84 取描述。因此此路径即使具有外部组名，在批量响应中仍没有字符串检查 ID。单文件响应在[转换时](lint-entry.md)省掉该字段。

局部检查走另一条路径。`LocalInspectionsPass` 在可能改用另一 reporting tool 之前保存 `originalShortName`，`createHighlightsForDescriptor` 在 512 设置字符串 ID。映射到宿主时 `injectToHost` 在 266 复制 ID。仅根据严重度、显示名或是否有修复都不能推出这两类标识相同。

`76d1a4b` 的 `crates/inspect/src/imports.rs` 中 `unnecessary_imports` 按引用名、重复路径、别名、同包条件、文档行和省略号注解做判断，跳过星号项。`source.rs` 在报告时定位到同一行首个 import 关键字，将 `UnusedImport` 传给 `Collector::add`。`lib.rs` 中 `add_from` 又把同一 ID 用于查级别、抑制、输出。这里同时缺少按语句登记的解析来源和外部组、显示键、输出 ID 的分离。以上复核限于同版实现的代码链路。
