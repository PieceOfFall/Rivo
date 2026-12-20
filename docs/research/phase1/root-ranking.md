# 一个文件在多处可见时如何确定归属和排序

IU-263.8311.190。上接[模块范围](module-order.md)生成的两个根容器。反编译遇到 Kotlin 闭包、类型分派和同名局部变量时用嵌套类及字节码复核。偏移按方法单独计数。

## 先查实际分支的配置来源

`CodeInsightContexts.isSharedSourceSupportEnabled` 进入 `CodeInsightContextEnabling.isSharedSourceSupportEnabledImpl`。10 先读项目 user data，未命中时按项目取锁，59 进入监视器，67 再读，98 才计算，112 缓存在项目上。单元测试模式允许消费一次性测试开关。其余遍历注册的 `MultiverseEnabler`，任一启用即真，控制流异常重抛，其他异常记录后继续。只修改注册值不能保证已经缓存的项目立即改路。

该发行包 `intellij.platform.ide.impl.xml` 注册的 `RegistryFlagMultiverseEnabler` 使用单参数 `Registry.is("intellij.platform.shared.source.support")`。`lib/util-8.jar` 的 `misc/registry.properties` 将它设为 true，且需要重启。基础资源之后可以再加载 `misc/registry.override.properties`。此处仅表示发行配置，不推断某个既有进程的值。

| 调用 | 值从哪里来 |
|---|---|
| `Registry.Companion.is(key)` | 11、14 解析配置并取布尔值。没有显式回退参数。 |
| `Registry.Companion.is(key, defaultValue)` | 9 检查组件加载状态。加载前在 16 直接返回实参。其余 23、26 正常解析，缺资源异常在 32 回退。 |
| `RegistryValue.resolveRequiredValue` | 4 先查已保存属性，30 其次查 JVM 系统属性，57 才查注册描述符的默认值与内置配置。布尔、整数与字符串有独立的已解析值缓存。整数格式错误会再读内置值。 |

因此 `lombok.dumb.mode.enabled` 和 `lombok.incomplete.mode.enabled` 在插件注册后要看 XML 的 true。`module.with.dependencies.scope.cache.max.total.entries.count` 注册值 −1 表示没有在那里设置最大权重。`java.correct.class.type.by.place.resolve.scope` 的 XML 注册值为 true。判断分支须区分打包值、项目覆盖、模块启用和组件加载阶段。

## 从文件索引取得根

`ProjectFileIndexImpl.getModuleSourceOrLibraryClassesRoot` 和复数形式均向 `WorkspaceFileIndex` 请求尊重排除、包括内容与不可索引内容、包括外部、排除外部源码、不可索引外部和自定义种类的文件信息。挑选内容类且携带 `ModuleOrLibrarySourceRootData` 的集合，或 EXTERNAL 集合。单数取首个符合的根。复数走 `FileSet2RootDescriptor.findModuleSourceOrLibraryClassesRootDescriptors`。

* 非工作区信息给空列表。单集合符合条件才转描述符。多集合依给定顺序遍历，首项先单存，遇到不同项才升为 `LinkedHashSet`，保序去重。
* `findFileSetDescriptor` 在 13 读集合自身的缓存，40 按当前工作区快照计算，非空才在 53 写入。`computeFileSetDescriptor` 对 dummy 数据只存根。实体指针解析为库时，56 找库桥，找不到则空。其余模块源码在 136 读模块，再否则在 166 尝试找 SDK。未知类型记录 trace 并返回空。
* `ScopeEntityKt.scopeEntityOf` 分别接收订单条目、根描述符或代码上下文。模块和库若能取桥的 `ModuleId`、`LibraryId` 则以 ID 为键，否则保留对象。SDK 保留实例。把 ID 还原为对象时按项目内模块名或当前工作区快照中的库 ID 查找，已释放的直接模块和 LibraryEx 返回 null。只有单元测试模式允许另按 SDK 主目录、名称、SDK 类型和解包后的实现类比较。

## 两种容器

经典模式的 `RootContainerScope.contains(file)` 于 129 找单个根，144 问 `ClassicRootContainer.containsRoot`。`rankOf` 读首次出现的正整数排名，未知为 0。`compareRanks` 对相等值返回 0，两个正值比较第二项与第一项，只有第一项为正则 +1，否则 −1。因此较小正排名优先。按含测试标志的 `isSearchInModuleContent` 还需模块在集合内，且选项包含位 8 或请求不是测试源码。

共享模式的 `EntrySetRootContainer.Companion.build` 把 `EnumeratedEntry` 还原为实体键。94 把生产和测试分别编码为最低位 1、2。首次出现的实体在 121 至 125 写入从 1 起的顺序左移两位再并入标志。已经存在的实体在 138、139 只按位或入新标志。无法取实体的条目跳过。同一实体多次出现时，顺序按首次，资格按并集。`merge` 合并多个容器时对后续容器的优先级偏移前一批最大值。重复键保留原优先级，仍只并低两位。

`ScopeEntityRoots.currentCache` 检查 `ProjectRootManager.getModificationCount`，变化后换新并发表。`rootsOf` 按实体延迟计算。模块依内容条目和源目录顺序读非空文件，只有至少一个测试根才分配测试标志数组。库取 CLASSES，SDK 取 root provider 的 CLASSES，无法还原给空数组。`EntityRootOrder` 内用首次下标加一建表，查时减一，缺失得 −1。

## 并非每个包含判断都要展开全部根

`EntrySetRootContainer` 把从描述符提取的所有者映射为条目。键命中直接检查资格。键不存在时，只有无归属的根会在 `findUnattributedRoot` 按内部表的迭代顺序试各实体的根，要求有下标并通过标志检查，取首个。SDK 可在单元测试模式走 `findSdkByValue`。其他已明确归属但没有表项的实体不回退。

* `acceptsRoot` 只将 ModuleId 和模块对象视为可能有测试根的实体。库和 SDK 无需按测试位筛选。模块没有测试根时要求位 1。模块含测试根时，下标非负则据实际类型检查位 2 或 1，下标为负在这个有归属路径放行。无归属路径在更早处要求下标非负。
* `priorityOf` 给出高位的实体顺序，无法接纳返回 0。`rankOf(RootDescriptor)` 需要精确根顺序时才读 `EntityRootOrder`，高 32 位放实体顺序，低位放实体内下标，未知下标用 2147483647。仅凭虚拟文件调用共享模式的 `rankOf(VirtualFile)` 或 `containsRoot(VirtualFile)` 会抛不支持操作。
* `RootContainerScope.contains(file)` 在 18 取全部根描述符，102 任一能查到实体即成立。带 context 的重载在 26 将声明的上下文转实体，失败直接 false。58 先做 `ownersOf`，138、153 再比较入选的归属和声明的上下文。普通模式则直接复用不带上下文的包含判断。
* `ownersOf` 对不超过一个描述符原样返回。同一虚拟根多个描述符在 120 选唯一所有者，不同根先用 `LinkedHashMap` 按根分组，再在 371 每组取一个。`firstOwnerOf` 在 40 查优先级，忽略零值，只有严格更小才替换首选，平局保留先到者。因此同一文件属于某个范围，不保证它的每一种上下文都通过检查。
* `getFileInfo` 用相同所有者选择。112 取实体，128 让 ID 对应到描述符携带的所有者，135 用项目上下文桥取具体上下文，去重。实体存在却未得到上下文的分支仍记作包含。183 的 `createContainingContextFileInfo` 区分不包含、包含但上下文未知、包含且上下文集合非空。经典模式只传空集合及 `contains`。

## 哪一项优先

`ModuleWithDependenciesScope.compare` 调 `RootContainerScope.compareByRank`。共享模式先求两边的 `BestRoot`。`accept` 在 11 查实体优先级，较小的正值替换现有项并清平局标记。62 至 84 判断同优先级且虚拟根不同，首次平局在 96 取原根的精确排名，119、124 与新排名取最小。优先级不同或都为零时直接比较优先级。同一正优先级且两边都没有平局并且根相同则返回 0，其他在 113、118、121 比较精确排名。

显式枚举全部根时，`materializeRoots` 按条目高位排序、按实体内顺序筛选生产和测试位，用集合去重并保留首次出现的文件。`getSize` 统计这份列表。`getApproximateSize` 直接累加所有实体的根数，不按资格筛选，也不跨实体去重。经典容器两者都按根表大小计数。

`RootContainerScope.uniteWith` 将传入集合中的同类范围按出现顺序取出，将自身放到末尾。找不到同类则返回 null。268 合并容器，经典模式对后续容器的根排名增加先前最大值并按根保留首次值。共享模式按前述实体规则。合并主模块与所有模块集合，任一含库即含库。返回 `ModuleWithDepUnion` 并保留剩余异类范围。注意 `ModuleWithDepUnion` 没有像 `ModuleWithDependenciesScope` 那样覆写 `compare`，父链最后到 `GlobalSearchScope.compare` 返回 0。不能由“仍有根排名表”推出合并范围仍调用同一个比较器。

## Rust 对照

基线 `76d1a4b` 的 `crates/classpath/src/catalog.rs` 以类名定位条目，保留根下标、归档路径并另存部分二进制配对。`crates/toolchain/src/idea/libraries.rs::analysis_libraries` 保存库来源及有序根。二者要继续对照当前文件选择了哪个模块、库表与 SDK，尤其是同根多归属、重复依赖的资格并集、同实体多根和合并范围平局。当前静态结论只说明排名和归属的产生，实际索引查找、类冲突处理和 PSI 文件对象的选择还要分别跟踪。
