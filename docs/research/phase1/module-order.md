# 模块范围的依赖展开

IU-263.8311.190。承接[文件范围](file-scopes.md)中 `moduleWithDependenciesAndLibrariesScope`。按 Java PSI 查询走到工作区实体和枚举器。偏移是各方法内的 BCI。范围名称里的 dependencies 从引用方找被依赖模块，dependents 从声明方找使用模块，只有前者走本页主链。

## 缓存和选项

`ModuleScopeProviderImpl.getModuleWithDependenciesAndLibrariesScope` 在 1、7、14 用 7 或 15 查项目服务 `ModuleWithDependenciesScopeCache`。键是模块对象与选项整数。Caffeine 从 `module.with.dependencies.scope.cache.max.total.entries.count` 取限额，`AnalysisImpl.analyzer.xml` 的注册默认值为 −1。只有大于 −1 时才设置按权重计的上限。反编译主文件将权重回调显示成无法还原的对象，嵌套类 `ModuleWithDependenciesScopeCache$cachedScopes$1$1.weigh` 在 13、16、21 明确返回根容器的 `getApproximateSize`。

| 范围入口 | 位组合 |
|---|---|
| 模块本身 | 1，含测试为 9 |
| 模块加库、模块加依赖 | 分别为 11、13 |
| 模块依赖加库 | 7，含测试为 15 |
| 模块运行范围 | 6，含测试为 14 |
| 生产源码、测试源码专用入口 | 分别传 0、8，实际根仍由枚举器决定 |

`ModuleScopeUtil.getOrderEnumeratorForOptions` 先从模块根管理器取枚举器。21 先打开递归。位 1 开启时，34、37 顺序调 `exportedOnly` 和 `compileOnly`。没有位 2 时 50、53 去库和 SDK。没有位 4 时 66 调 `withoutDepModules`。没有位 8 时 80 开 `productionOnly`。运行入口没有在此处显式调用 `runtimeOnly`。

`OrderEnumeratorBase.exportedOnly` 取决于调用当时递归位是否已设置。上述次序把限制写入 `myRecursivelyExportedOnly`，因此只在离开起始模块后排除未导出项。先调用导出限制才会设置无条件的 `myExportedOnly`。这两个开关不能混为一个。

## 原始顺序来自哪里

`ModuleRootComponentBridge.orderEntries` 在 15 用当前根模型和订单根缓存构造 `ModuleOrderEnumerator`。`RootModelBridgeImpl.getOrderEntries` 读延迟数组。模块实体缺失时空数组。否则按 `ModuleEntity.getDependencies` 的既有次序逐个保留索引，并由 `Companion.toOrderEntry` 做五种映射。

| 工作区实体 | 映射 |
|---|---|
| `ModuleDependency` | `ModuleOrderEntryBridge`。导出位、scope 和 productionOnTest 来自实体。按符号 ID 在当前 storage 取模块实体并找对应模块，再交给 accessor。名字另取实体 ID 的名字。 |
| `LibraryDependency` | `LibraryOrderEntryBridge`。库根来自 `getRootProvider().getFiles(type)`，无提供者返回空数组。 |
| `SdkDependency` | `SdkOrderEntryBridge` |
| `InheritedSdkDependency` | `InheritedSdkOrderEntryBridge` |
| `ModuleSourceDependency` | `ModuleSourceOrderEntryBridge`，自己的源码条目在列表里的位置也会影响顺序。 |

`ModuleOrderEnumerator.forEach` 在递归且未传 processed 集合时新建集合，以根模块筛选一次 `OrderEnumerationHandler.Factory`。`processEntries` 更新按名查模块的映射。`doProcessEntries` 在 29 检查取消，已处理的模块跳过，逐项在 88 决定跳过、递归或交给消费者。递归在 134 立即进入目标模块，携带同一已访问集合和起始模块的处理器，firstLevel 改为 false。回到当前模块后从下一项继续。171 调消费者，返回 false 使当前层方法返回。递归调用本身为 void，外层没有用子层布尔值提前结束。

## 单条依赖的判断次序

`OrderEnumeratorBase.shouldAddOrRecurse` 的分支可以按下列顺序重建。

1. 自定义条件不通过即跳过。52 起限制 JDK 必须在首层且未禁用。90 排除禁用的库。禁用依赖模块且未递归才在 124 直接排除模块边。即使启用递归，144、160 也排除非根模块的源码条目。另有独立禁用所有模块源码条目的开关。
2. 245 依自定义处理器顺序取第一个非 DEFAULT 结果。DO_NOT_ADD 跳过。对于可导出项，只有 DEFAULT 才走下一步的 scope 过滤。强制加入仍会检查导出位。
3. 对可导出项，在 331、346 算测试编译资格。`isForTestCompile` 或 RUNTIME 且任一处理器允许把运行依赖加进测试编译时成立。仅编译时，生产编译与该资格至少一个须真。仅运行时，生产或测试运行至少一个须真。若另开仅生产，437 至 475 要求至少一种生产用途成立，并分别满足已开启的编译和运行位。
4. 496 取导出位。一般不可导出类型默认按已导出，JDK 例外。未导出且全局要求导出，或 529 的递归导出位开启且不在首层，均跳过。
5. 递归模式下，模块边在 578 用模块名查映射。找到模块且 599 检查所有处理器都允许递归，607 返回 RECURSE。该条目不再交给普通消费者。无法递归时才在 628 再查禁用依赖模块位，剩余返回 PROCESS。

`com.intellij.openapi.roots.DependencyScope` 枚举构造参数如下。按行读四个布尔值，尚未加插件修正。

| Scope | 生产编译 | 生产运行 | 测试编译 | 测试运行 |
|---|---|---|---|---|
| COMPILE | 是 | 是 | 是 | 是 |
| TEST | 否 | 否 | 是 | 是 |
| RUNTIME | 否 | 是 | 否 | 是 |
| PROVIDED | 是 | 否 | 是 | 是 |

## 一次范围计算中哪些插件决策有效

`OrderEnumerationHandler` 的默认项为不额外加 RUNTIME、允许依赖方的测试根、允许递归。第一项取任一 true，后两项只要一个处理器返回 false 就关闭。启用条件来自模块实例和插件扩展列表。

* `MavenOrderEnumeratorHandler.FactoryImpl` 调 `MavenUtil.isMavenizedModule`。模块未释放且 `ExternalSystemModulePropertyManager.isMavenized` 才启用，已释放异常返回 false。允许 RUNTIME 进入测试编译，排除依赖模块测试根，禁止递归。模型已经提供的依赖项仍逐一处理。
* `GradleOrderEnumeratorHandler.FactoryImpl` 要求有效模块的外部系统 ID 对应 Gradle。根据外部根路径和关联设置取 resolveModulePerSourceSet，缺失为 false。只有未按 source set 拆模块时额外纳入 RUNTIME 与依赖模块测试根。禁止递归。普通 Gradle 的额外模块输出根限 CLASSES。
* Gradle 工厂创建处理器前会再问 Gradle 扩展列表。`KotlinGradleOrderEnumerationHandler.Factory` 有 first 顺序，要求 Kotlin facet 的 mppVersion 非空。沿用 Gradle 递归规则，另允许依赖模块测试根。父类未处理自定义根时还会检查新版多平台模块，从外部项目信息按内部模块名选 source set，按生产和测试开关读取 Kotlin 输出路径，转换 URL 去重。
* `JSOrderEnumerationHandler` 要求模块支持 Web 功能。对于带脚本库属性且有源文件 URL 的库条目，使用这些 URL 并报告已处理，不再取默认库根。上述三种依赖开关沿用基类。

这些条件来自代码。发现 pom 或 Gradle 文件本身无法证明对应导入标志、插件或处理器的运行状态。

## 从条目到根

`ModuleWithDependenciesScope.RootCalculator` 在 15 查共享源码开关。两种模式都让模块源码条目和模块依赖条目贡献 SOURCES，其他条目贡献 CLASSES。另一路 `ModuleScopeUtil.calcModules` 用相同选项枚举，模块依赖取目标模块，源码条目取所有者模块，非空才加入集合。这个集合本身没有表达各个根的先后名次。

`OrderRootComputer.forEachContributingEntry` 的闭包在 72、171、195 分别交出三种输入。下表中 T 表示未限制仅生产，D 表示所有处理器允许依赖模块测试根，P 表示当前模块边的 `isProductionOnTestDependency`。P 在此处读取的条件是该边进入 PROCESS，已经 RECURSE 的边不会在这里再走一次。

| 实际交给消费者的项 | includeProduction | includeTests |
|---|---|---|
| 模块源码 | true | T 且（D 或根模块本身） |
| 可取得模块的模块边 | 非 P | （T 且 D）或 P |
| 库或 SDK | true | true |

经典模式经 `OrderRootsEnumeratorImpl.getRoots` 转 `ClassicOrderRootComputer.computeRoots`，按加入顺序用 `LinkedHashSet` 去重。此路径传入了依条目变化的根类型函数，没有调用 `usingCache`。`checkCanUseCache` 对这种函数、定制 SDK 提供器、排除自身输出三种情形都有限制。

* 模块来源且要生产时，`collectModuleRoots` 在 58 取 `getSourceRoots(includeTests)`。仅测试时在 77 用 `JavaModuleSourceRootTypes.TESTS`，同时包含测试源码与测试资源。`RootModelBase` 依内容条目、源目录的原顺序收集非 null 文件。`RootModelBridgeImpl` 把实体的 content roots 依次包装为 `ContentEntryBridge`，后者把对应 source roots 包装为 `SourceFolderBridge`。文件由实体 URL 指向的虚拟文件指针取得。类型经 `SourceRootTypeRegistry` 解析，找不到则用未知种类，测试属性取所获类型的 `isForTests`。
* 模块默认根取完仍在 208 调各处理器的 `addCustomModuleRoots`。把每次返回的 URL 转虚拟文件并忽略 null，该处理器返回 true 则停止后续追加。库与 SDK 不同，指定的 SDK 根提供器可直接替换。其他情况先尝试自定义 URL，只有没有处理器表示已处理时才取 `getRootFiles(type)`。
* 经典模式在 `calcRoots` 的 32 拿数组，80、94 按首次出现写入从 1 开始的排名。共享源码模式在 `calcRootsMultiverse` 的 50、55 走 `getEnumeratedEntries` 和 `EntrySetRootContainer.Companion.build`，有序去重的是条目、根类型和两个包含位构成的记录。不能假定所有经典路径的自定义根回调都在共享模式中执行。

## 失效

`ProjectRootManagerImpl.fireRootsChanged` 在已释放时返回 false。正常路径要求写权限并检查没有重入，在 45 清范围缓存，49 增修改计数，55 发根变更事件。`ProjectRootManagerComponent.clearScopesCaches` 调父类后在 15 清 `LibraryScopeCache`。父类的 `clearScopesCachesForModules` 先清项目根缓存并对每个模块调 `dropCaches`。`ModuleRootComponentBridge` 清枚举根缓存和根模型延迟值。子类在 39 清项目的模块范围缓存，73 逐模块调 `clearScopesCache`，模块范围提供器丢弃依赖方测试范围和依赖内容范围。`ModuleImpl.dispose` 也会清项目模块范围缓存。

## 静态对照

基线 `76d1a4b`，尚未据此改动计算或做运行对照。

| 位置 | 从代码可区分的情况 |
|---|---|
| `crates/toolchain/src/idea/mod.rs::visible`、`compile_modules` | 使用队列展开模块，先加入起点测试集（如需）再收生产集。跨一层编译要导出。`edge.scope.included(direct && root.tests, runtime)` 仅向第一层传测试资格。`compile_modules` 返回模块名集合，不能提供条目之间的顺序。 |
| `crates/toolchain/src/idea/libraries.rs::libraries`、`analysis_libraries` | 前者按模块逐库处理，测试位受 direct 限制。后者用栈按 `module.idea.order` 保持模块和库的交错次序，按请求测试位筛 TEST。不能把前者的队列观察套在后者上。 |
| `crates/classpath/src/checks/hierarchy.rs::compile_scope`、`SourceScope::includes` | IDEA 模型用 `compile_modules`，其他模型用 `ProjectModel::transitive`。源码可见性在目标是测试根时要求来自同一模块测试。Java 的默认枚举器允许在测试编译中引入依赖模块测试根，而 Maven 处理器会关闭该项。 |
| `crates/project/src/idea/layout.rs::Scope::included` | TEST 由传入 tests 决定，RUNTIME 要求 runtime。Java 的枚举器在处理编译依赖时另外问处理器能否把 RUNTIME 加入测试编译。该差异要结合导入后的模块标志及原始依赖项判断。 |

下面仍需核实根容器如何给定文件排名、选择上下文、反向依赖计算，以及外部工程如何把依赖写入工作区实体。
