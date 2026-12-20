# 同一虚拟文件的 Java PSI 上下文

构建 IU-263.8311.190。承接[根的归属](root-ranking.md)。这里区分“某个范围认可什么实体”和“一个文件能以哪些上下文建立 PSI”。两处都读文件索引，但所得集合不一定相同。`CodeInsightContextManagerImpl` 的 Kotlin 协程和闭包以发行包内 class 的指令为准，另用 CFR 复核控制流。下面的数字是各方法内偏移。

## 文件到候选上下文

`CodeInsightContexts.anyContext()` 与 `defaultContext()` 返回两个不同单例。关闭共享支持时，管理器给出的上下文列表是单项 default，首选也直接是 default。开启时，`CodeInsightContextManagerImplKt.ensureReadAccess` 对非轻量虚拟文件作读权限软断言。`getCodeInsightContexts` 转 `getContextsOf`，以虚拟文件查 allContexts。

`computeContexts` 依 `multiverse.codeInsightContextProvider` 的实际延迟序列逐个询问。83 调 `getContextSafely`，控制流异常继续抛，其余异常记录后按 NotOwned。遇 NotOwned 才继续。第一个 Contexts 在 112、121 取列表并压成单对象或数组，立即作为答案。没有提供器认领则给 default。`Answer.Contexts` 的构造器禁止空列表，已认领且没有专用上下文须显式给 default。底层 `toContextOrArray` 虽能表示空数组，该能力不会使空的 Contexts 构造合法。

### 项目模型提供器

`intellij.platform.projectModel.impl.xml` 注册 `ProjectModelEntityContextProvider`。`getContexts` 对默认项目直接 NotOwned。45 查 `WorkspaceFileIndexEx.findFileSets(file, true, true, true, true, false, false, false)`。空集合返回 NotOwned。76 取当前不可变快照，同一批指针共用此快照。单个集合在 106 提取，缺失则放弃认领。多个在 227 逐一提取非空值，267 使用保留首次出现次序的 distinct，全部缺失也放弃。

`WorkspaceFileSetRecognizer.getEntityPointer` 可能返回空。`extractContextFromPointer` 先在快照解开指针，失败或不认识的实体都跳过。

| 所指实体 | 上下文来源 |
|---|---|
| `SourceRootEntity` | 经内容根找到模块，在 46 取模块符号 ID |
| `ContentRootEntity` | 直接经模块在 81 取模块符号 ID |
| `LibraryEntity` | 111 取库符号 ID |
| `SdkEntity` | 141 取 SDK 符号 ID |

`ModuleContextImpl`、`LibraryContextImpl`、`SdkContextImpl` 以相应符号 ID 比较和散列，另保留项目引用。读取实际对象时，在项目**当前**快照按 ID 重查，缺实体就没有模块、库或 SDK。不能将上次从相同 ID 取到的对象无限期复用。

另一路 `ProjectModelContextBridgeImpl.getContext` 从模块、库或 SDK 对象逆查。模块和库查相应工作区实体，SDK 用版本化实体存储的带参数缓存，内部空值哨兵还原成 null。这个接口服务于范围的 `getFileInfo`。它与文件直接询问提供器的入口不同，例如文件提供器可以从内容根直接得到模块，而根排序先要求属于模块源码或外部类根。

## 首选与已经绑定的上下文

`getPreferredContext(file)` 在 76 取候选。单对象直接返回并断言不能是 any。数组在 138 查询另一张 preferredContext 表。`findOwnerOf` 只拿第一个候选，取首个声明 `isOwnerOf` 的提供器。项目模型提供器认领 ModuleContext、LibraryContext、SdkContext。

`selectPreferredContext` 没有所有者时 16 返回第一项。否则 43 询问该提供器。无提名或非控制流异常时 73 取第一项。85 检查提名是否在候选内，不在则记录警告并在 148 回退第一项。`ProjectModelEntityContextProvider` 沿用接口的 `getPreferredContext`，方法体返回 null，因此正常选择是候选首项。不会再转向下一个提供器。

`CodeInsightContextUtil.getCachedCodeInsightContext(PsiFile)` 读 provider 上的原始 user data。`getCodeInsightContextRaw` 在 11 取值，缺失在 24 当作 default。写入时 `setCodeInsightContext` 将 default 转成 null，112 更新 user data。`getCodeInsightContext` 在共享支持开启时仅对原始 any 触发推断。`inferContext` 在 68 取首选，75 试着绑定。`trySetContext` 在 21 先问文件管理器，35 优先返回它接受的实际值，只有返回 null 才在 39 直接写 provider。推断所得若不是 any，在 89 还会检查不在冻结 PSI 版本的区间中。

`ensureContextRelevant` 对非轻量文件且 context 非 any 的请求会检查是否仍在候选中。共享开关关闭或显式允许不相关上下文的动态作用域内不检查。不符合时是错误诊断，不能擅自将其换成 default。

## 两张表的并发语义

allContexts 和 preferredContext 都用 `AtomicMapCache`，工厂创建弱键软值并发表。`getOrPut` 在 26 读 key，未命中时 37 调工厂，52 用 `putIfAbsent` 接受先发布的值。并发未命中时允许多个计算，缓存接受的结果未必是本次计算对象。局部删除只操作已初始化的表，全量失效把版本化引用设为 null。

`VersionedPsiReference` 经 `InternalPsiVersioning.getCurrentPsiVersion` 优先取线程绑定的版本，否则取已发布的最新版本。读取由 `VersionedPayloadMap.lowerBound` 按版本定位。新表建立后再次读取已有版本值，若另一方已发布则返回它，否则比较并交换 payload map。出现多个版本时登记后续清理。这里的版本、根管理器修改计数和文件内容的时间戳不能互换。

## 两种失效和通知

构造器 112 订阅提供器列表变化，116 订阅各提供器，122 安装 VFS 监听，145 启动重查队列消费者。全量和指定文件请求使用不同回调。

* `ProjectModelEntityContextProvider.subscribeToChanges` 对工作区 CHANGED 主题的 `beforeChanged` 和 `changed` 都调用不带文件的 `requestInvalidation`。`InvalidationBulkFileListener.before` 只筛移动事件，196 取被移动文件，205 猜测所属项目，按项目去重后 295 做全量失效。应用级订阅用原子开关只安装一次。
* `invalidateAllContexts` 要求写权限，7、14 依次清首选表和全体表，40 同步发布无参 `contextsChanged`，52 再 `tryEmit` 变化流。流无回放，有一个额外缓冲位，溢出丢最旧项。提供器列表变更也有重新订阅和失效路径。
* 带文件的 `requestInvalidation` 对空集合立即返回，其他先转集合后 `trySend`。`consumeRecheckRequests` 从通道收到一批后在 213 连续尝试取出已到达批次，236 向 LinkedHashSet 合并，303 启动重查。协程取消异常检查当前作业是否仍活跃，控制流异常继续传播。`requestInvalidationNow` 另有同步读、非空才写的路径。
* `checkAnswers` 在 40 跳过已失效的虚拟文件。52 查不到 allContexts 缓存时直接列为改变，命中才在 70、73 重算比较。`isAnswerChanged` 对数组用有序相等，内容或顺序改变即真。相等的单项为假。相等的数组在没有首选缓存时也为真，有首选时再于 44 比较新计算的首选。
* `invalidateContexts(files)` 在 11、22 只删指定键，49 同步发布带文件的事件。该方法没有全量路径的 `tryEmit`。`CodeInsightContextChangeListener` 的默认带参实现转发到无参回调，因此接收者仍可能选择更大范围的失效。

## Rust 对照

基线 `76d1a4b` 的 `crates/project/src/idea` 保存工程与根，`crates/classpath/src/catalog.rs` 建库条目目录，`crates/java/src/index` 保存 Java 源码事实。此处需对照文件版本、声明所处实体、多个上下文的顺序以及首选是否已绑定。文件路径不变并不意味着所属模块或可见 SDK 未变。当前只核实到上下文选择和事件发布。文件视图缓存如何接受绑定、如何恢复旧 provider 及具体订阅者的处理仍需分别追踪。
