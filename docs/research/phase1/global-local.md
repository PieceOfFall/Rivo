# 全局检查怎样参加局部检查

IU-263.8311.190。[本地工具选择](local-tools.md)在 164、186 区分包装器。GlobalInspectionToolWrapper.getSharedLocalInspectionToolWrapper 在 1 取全局实例，7 调 getSharedLocalInspectionTool。若为空，19 对 cleanupTool 做断言，返回 null 时该项无法作为局部工具进入后续。否则 51 构造匿名 LocalInspectionToolWrapper，直接传得到的局部实例。匿名类只把 getDisplayName、getLanguage 转回全局包装器，局部实例不会自动获得全局 EP 的所有字段。

对同版 globalInspection 的 56 个声明，按返回 LocalInspectionTool 的描述符追基类和桥接方法。44 个落到 GlobalInspectionTool 的默认 null。下列 12 个覆写分两类。这里统计静态声明，在项目中仍有插件加载、启用、文件和语言筛选。并未调用 runInspection 去替代局部路径。

## 返回实例字段

这三项在具体方法偏移 1 用 getfield。每次局部包装器都是新建，包装的工具随全局实例复用。

| EP 短名 | 来源及命名 |
|---|---|
| unused | UnusedDeclarationInspection 经 UnusedDeclarationInspectionBase 的桥接方法转入具体返回类型，读 localInspectionBase。createUnusedSymbolLocalInspection 创建 UnusedSymbolLocalInspection。其 getShortName 与 getID 都直接返回 `unused`，getAlternativeID 返回 `UnusedDeclaration`。核对抑制时不要把[历史配置合并名](profile-merge.md)直接当成这里的 ID。 |
| RedundantThrows | RedundantThrowsDeclarationInspection 构造时传 this 创建 RedundantThrowsDeclarationLocalInspection，读 myLocalInspection。短名、显示名委托全局，局部类有自己的 buildVisitor。 |
| CssUnusedSymbol | CssUnusedSymbolInspection 读 myLocal，类型 CssUnusedLocalSymbolInspection。取全局类简单名按 InspectionProfileEntry.getShortName 截尾。语言 CSS，不能直接计入 Java 文件的局部集合。 |

## 每次取得时构造

具体方法在 0 用 new，除 Kotlin 条目在 12 调构造器，其余在 5 传全局实例调用构造器。

| EP 短名 | 局部实现 | 传递和分派 |
|---|---|---|
| BooleanMethodIsAlwaysInverted | BooleanMethodIsAlwaysInvertedLocalInspection | 短名委托全局，经 AbstractBaseJavaLocalInspectionTool 的访问器转到 checkMethod。 |
| UnusedReturnValue | UnusedReturnValueLocalInspection | 全局类叫 UnusedReturnValue，短名委托全局，同样经 checkMethod。 |
| SameParameterValue | SameParameterValueInspection.LocalSameParameterValueInspection | 短名委托全局，内部类覆写 UAST 访问器入口。 |
| SameReturnValue | SameReturnValueInspection.LocalSameReturnValueInspection | 短名委托全局，内部类覆写 UAST 访问器入口。 |
| WeakerAccess | AccessCanBeTightenedInspection | 由 VisibilityInspection 创建。局部短名直接返回 WeakerAccess，有自己的 buildVisitor。 |
| StaticMethodOnlyUsedInOneClass | StaticMethodOnlyUsedInOneClassInspection.StaticMethodOnlyUsedInOneClassLocalInspection | BaseSharedLocalInspection.getShortName 是 final，读取 mySettingsDelegate.getShortName()。内部类构造访问器。 |
| MissingPackageInfo | MissingPackageInfoInspection.LocalMissingPackageInfoInspection | 同一 BaseSharedLocalInspection 委托，内部类构造访问器。 |
| PackageNamingConvention | PackageNamingConventionInspection.LocalPackageNamingConventionInspection | 同一 BaseSharedLocalInspection 委托，内部类构造访问器。 |
| PackageName | PackageNameInspectionLocal | Kotlin 的 PackageNameInspection 还在 9 取 namingSettings 一并传入。短名委托全局，有自己的访问器。 |

`crates/inspect/src/profile.rs` 的名字到规则映射不能单独表达实例共享与重新构造的差别。要按全局配置、局部实例、报告的工具与[最终高亮](local-highlight.md)逐层核对。各局部访问器对 PSI 的判断仍须分别追踪。
