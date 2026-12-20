# 何时复用同一个文件的 PSI 视图

IU-263.8311.190。接[上下文选择](context-selection.md)。下列偏移按同构建外部类及嵌套类的 JVM 方法计。一个 FileViewProvider 可以为多种语言提供 PSI，同一路径也可能有多份 provider。这里关注四个工具取得 PSI 前的身份和生命周期。

## 从文件管理器到视图

`FileManagerImpl.findFile(vFile)` 传 anyContext。带上下文的重载断言读权限或版本化环境，目录返回 null，无效文件警告后返回 null。54 派发待处理事件，调用 `findViewProvider`，66、71 用 provider 的基础语言取 PSI。

构造文件管理器时按项目共享源码开关选择经典或共享缓存，另建轻量文件缓存。正常查找按 `LightVirtualFile` 决定路线。查单个已缓存视图时则先查普通表并尝试恢复，若在无常规锁的版本化区间直接返回，否则缺失才查轻量表。

| 路径 | 缓存身份与持有方式 |
|---|---|
| `ClassicFileViewProviderCache` | `AtomicMapCache` 包装 `ConcurrentWeakVersionedValueHashMap`，以虚拟文件取 provider，没有第二层上下文键。 |
| `LightFileViewProviderCache` | 当前缓存创建独立的 `HARD_REFERENCE_TO_PSI` 键，放在文件 user data 上，以 `putUserDataIfAbsent` 接受先写入者。另用同步弱集合跟踪文件。上下文绑定在 `FileManagerImpl.trySetContext` 直接安装。 |
| `MultiverseFileViewProviderCache` | 同类版本化外表以虚拟文件取 `FileProviderMap`，内部再以实际上下文选弱值。`findViewProvider` 在 15 先查且按需恢复，36 查重入时的临时 provider，60 才创建，70 用 `cacheOrGet` 取得实际胜出的对象。 |

新建用 `NewFileViewProviderFactoryImpl`，事件开关来自 `!LightVirtualFile.shouldSkipEventSystem(file)`。有效性比较时专用入口在临时允许无关上下文的作用域里创建。`FileManagerImpl.createFileViewProvider` 只有在单元测试、非压力测试且不在无锁版本区间时主动做上下文相关性检查。69 查 `LanguageUtil.getLanguageForPsi`。语言缺失时 84 依文件类型找工厂，有语言时 98 依语言找工厂。选定的工厂不存在就在 129 构造 `SingleRootFileViewProvider`，不会因为语言工厂缺失而重试文件类型工厂。150 仅在共享支持开启时写上下文。

## 同一文件的上下文表

`FileProviderMapImpl` 内部是可原子替换的快照。读的时候先按给定键准确取值。只有给的是 any 且没有精确命中才在 94 调 `findAnyContext`。表的默认项、项目首选上下文与 DefaultContext 单例是三个独立概念。

* `EmptyMap` 读空，新增转单项。`OneItemMap` 持弱引用，`size` 固定 1，即使值已被回收也要到 `processQueue` 才可能变为空表。加不同键且旧值仍在时升级为 `ManyItemMap`，旧键为表的默认键。旧值已消失则只留新项。
* 多项表新增时重建弱值表，复制其他仍存活的项。默认键仍活跃则保留，否则用新键。删除或处理引用队列后按剩余活跃项降成空表、单项或继续多项。移走默认项时取迭代遇到的第一个存活键。这里不能换成按路径或名字排序的首项。
* `findAnyContext` 先看快照大小与默认值。默认弱值已经清掉时重读现表、处理引用队列并比较交换。连续 1000 次仍无法取到默认项会检查取消，报告错误并返回 null。内部比较交换循环也每 1000 次检查取消。

### 竞争和首次绑定

`cacheOrGet` 循环读快照。已有精确值就在 108 返回。any 请求只在空表时加入，非空表先取默认值，存在则 214 返回。否则处理队列，299 至 300 使本轮不发布，453 回循环。

具体上下文到来时，若表中还存 any，它必须是唯一一项，否则抛参数错误。367 对旧 provider 调 `trySetContext`。375 是对象身份比较，返回值和所求上下文为同一对象才直接在 434 返回旧 provider。否则重读，避免覆盖另一个线程确定的绑定。没有 any 才新增。473 比较交换成功后 502 在 provider 上存回指该表的强引用，506 返回新 provider。

`trySetContext` 在 52 比较当前 any 项和待绑定 provider。相同则 171、178 从快照移去 any 再以具体键加入同一对象，208 比较交换，237 安装上下文。若 any 项已不同，57 扫所有存活项，116 按 provider 身份找并发设置的键，158 安装并返回该实际键。找不到返回 null。删除同样在 50 要求当前值与待删对象相同，避免旧引用删除替代者。

## 视图何时可能失效

文件类型改变时 `FileManagerImpl.processFileTypesChanged` 用重入位保护写操作。先发属性即将变更的事件，清理无效目录并标记可能失效。按入参决定是否同时清除 provider，随后发布属性变化，finally 恢复重入位。`PossibleInvalidationKt.markPossiblyInvalidated` 断言不是自由线程 provider，写 `IN_COMA`，调用 provider 的对应方法并清 PSI 缓存。查询失效位时还会看文件映射表的标记。

`MultiverseFileViewProviderCache.markPossiblyInvalidated` 先增加智能指针管理器的失效计数，再将已初始化表中各个文件映射和存活的 provider 标记为待确认。取值时只有被标记的映射才经 `CancellableSynchronizer` 在该映射上同步判断。

### 重建并比较

`ValidityEvaluatorImpl.getRecreationFailureReason` 在 19 排除无效虚拟文件。临时存储 `TemporaryProviderStorageImpl` 是按线程持有、按虚拟文件查找的表。50 检查重入并报告递归，先放 null 占位，133 创建比较用视图，再放视图本身。159 调 `FileManagerImpl.areViewProvidersEquivalent`。

1. 19、25 比实现类。48、54 比文件类型对象。77、85 比基础语言对象。108、114 比语言集合。任意一项不同就返回各自的差异说明。
2. 143、151 分别取基础语言的 PSI。都非空时 192、199 比实际实现类。若任一为空则 170 比对象，只有同为空才通过。
3. 等价时还要验原 provider 缓存的每份 PSI。284 的 `isValidOriginal` 允许自己为原件或原件仍有效。失败时保留具体原因。正常、不等价和异常出口在 367、196、404 都移除临时项，临时抽象视图另在 PSI 修改区间标为失效。这里要按字节码区分存放错误描述和临时 provider 的局部槽。

经典和轻量缓存查到待确认的抽象视图时，若有线程内临时项则优先返回临时项。`evaluateValidity` 不再被精确缓存的对象返回 false。未标记则 true。需要比较时按 default 上下文重建。通过则去掉标记，检查缓存身份与已有 PSI 有效性。失败则移除原项并去掉其标记。

### 共享文件整体恢复

`evaluateValidityUnderLock` 在 1 检查文件，18 遇到当前线程的临时项且请求有上下文时构造临时单文件映射。52 调 `canFileMapBeResurrected`。后者在 18 取表中首个存活的 entry，59 用其 provider 和键作重建比较。表空、文件无效或首项无法重建时，不能由其他映射补救。

* 失败时在 61 按文件和旧映射对象做条件删除，66 清旧表及其 provider 的待确认标记，返回 null。
* 通过且不在无锁版本区间，80 调 `reassignProvidersWithOutdatedContextToActualContexts`。由当前上下文列表建有序待用集合，遍历现表，仍在当前列表的键从集合中移除，其他 provider 进入过期列表。95 按顺序 zip 过期列表和未用上下文。每一对记录旧到新，在 201 移旧，217 安装新上下文，225 重新缓存并要求返回同一 provider。剩余过期项记录映射到 null，378 移除并清标记。这里没有按文件路径重新生成一组全新的对象。
* 有改动且存在 `SmartPointerTracker` 时在 120 推入映射，129 去掉待确认标记。共享缓存的 `evaluateValidity` 在 45、48 按原始上下文请求恢复，并在 66 重读可能变化的上下文，69、75 核对新表该键下仍为原对象。

## 智能指针如何跟随上下文

`SmartPointerTracker.pushContextMapping` 同步将映射排入列表。`revalidate` 在 14 至 27 比较失效计数，仅当当前计数增加时处理。若已排入映射，67 按顺序合成，76 清队列，83 重映射。`composeMappings` 先把已有非空目标继续穿过下一张映射，再补入尚未出现的源键。已经映射到 null 的原键不会被后来的同名键复活。`remapContexts` 刷新存活的上下文 holder 并去掉旧键。已知没有相关键时可跳过逐指针重映射。

没有待用映射才在 92 走 `dropDeadContexts`。37、54 取文件现有上下文并比较已知集合。旧集合、失效集合、现有集合都只有一项时，在 182、222 直接改用新 holder。其他情况下只把死去的上下文对应项指向空上下文。`SelfElementInfo.restoreFileFromVirtual` 在重新验证后再次读 holder。空上下文直接失败，其他才在临时允许无关上下文的作用域内 `PsiManager.findFile(vFile, context)`，语言为 ANY 时再取基础语言。这一层的空值不是任意上下文请求。

## Rust 位置

基线 `76d1a4b` 的 `crates/java/src/index/mod.rs` 通过 `invalidate` 记路径或标记扫描，`snapshot_for` 先取已有快照，逐个规范化请求路径并去重，文件文本校验失败或新增时触发第二次快照。`crates/java/src/index/snapshot.rs` 保留已交付读者的快照。复核要分别判断“内容版本相同”“文件视图可重用”“上下文可以重新绑定”“指针还能恢复”。本页尚未覆盖各语言实际创建的 PSI 类型、AST 和 stub 的互换、所有文件系统事件来源。
