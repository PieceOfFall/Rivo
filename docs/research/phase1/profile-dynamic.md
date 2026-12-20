# 项目如何增删动态检查

IU-263.8311.190。由[方案选择](profile-selection.md)回查 ProjectInspectionToolRegistrar、Dynamic_inspectionsKt、DynamicInspectionDescriptor、KtsDynamicInspectionsProvider 和 KtsInspectionsManager。偏移定位到同版 JVM 方法内部。这里核对读取工程脚本的代码路径，未编译、运行或加载任何工程脚本。

## 创建工具与等待初始化是两个调用

* ProjectInspectionToolRegistrar 构造器在 18 取 dynamicInspectionsFlow，27 把上游放到 Default，38 用初值 null 建懒启动的 StateFlow。另建 CompletableJob 和启动方式 LAZY 的订阅。88 向[应用供应者](profile-supplier.md)注册新增和移除事件转发。
* createTools 在 4 启动订阅，14 读取**当下**的值。null 按空列表，非空逐一取描述符的 toolWrapper。177 调应用 createTools，187 在其后追加取到的动态包装器。独立的 waitForDynamicInspectionsInitialization 在 4 start、15 join。createTools 本身没有等待首轮编译。不能由这点反推调用之前无人等待。getDynamicInspectionDescriptor 从当前集合按包装器的 shortName 找第一个与 toolId 相等的项，未初始化或未找到返回 null。
* DynamicInspectionDescriptor.Companion.fromTool 按 LocalInspectionTool、GlobalInspectionTool 分支，类型不符抛 IllegalStateException。局部和全局描述符都惰性创建包装器。DynamicLocalInspectionToolWrapper 和 DynamicGlobalInspectionToolWrapper 的 createCopy 重新包装同一工具实例。LocalWithCustomWrapper 则由 wrapperFactory(tool) 惰性提供。不能沿用普通 EP [重建实例](profile-supplier.md)的假设。
* 描述符类没有按短名重写 equals。订阅的 `$updateInspectionProfilesSubscription$1$1.emit` 忽略 null，初始上次值是空集。变化时 45、63 用集合差得到新增和移除，182 开始向监听器发送旧集合独有项的 toolRemoved，310 到新增项的 toolAdded。保存本轮值后 342 请求 daemon.restart。路径 26、352、369 分别在集合相等、正常更新和异常离开时完成初始化 Job，异常继续抛出。即使某个短名仍在，也可能发生先移除再新增。

## 上游何时有值

1. Dynamic_inspectionsKt 用 callbackFlow 监听 dynamicInspectionsProvider。扩展增删都 trySendBlocking(Unit)。awaitClose 销毁监听器对应的 disposable。容量 1 且 DROP_LATEST，onStart 主动发一次，按最新变化重建流，最后 distinctUntilChanged。
2. `$dynamicInspectionsFlow$$inlined$flatMapLatest$1.invokeSuspend` 在 69 重新取 extensionList，154 为每个提供器调用 inspections(project)，170 为空流补 emptySet。245 合并各流最新值，数组展开后 toSet。263 给整体空流再补 emptySet，295 emitAll。新一次扩展变化会替换上次的收集任务。
3. 静态 XML 内找到 KtsDynamicInspectionsProvider，提供器名 FlexInspect。从 KtsInspectionsManager 的流滤去 null。`$inspections$$inlined$mapNotNull$1$2.emit` 在 195 检查有无 Compiling，216 检查 headless。两者同时成立时丢弃本次发射，保留前值。否则 288 只取 Compiled，381、384 取编译结果中的 inspections，396 展开，412 去重，480 发出。空集合是有效更新，和不发射的效果不同。
4. KtsInspectionsManager 的 `ktsInspectionsFlow_delegate$lambda$0` 在 Default 调度，惰性共享、初值 null，空流补空集合。Boolean.getBoolean("inspection.kts.disabled") 为真时上游 emptyFlow。否则优先 project.basePath，再 guessProjectDir，两者都没有则 flowOf(emptySet)。进入该目录的 `inspections` 子目录，KtsInspectionsManagerKt.collectAllInspectionKtsFiles 在 IO 上 runInterruptible 调 Files.walk，按文件名 endsWith("inspection.kts") 收集，NoSuchFileException 视为空。VFS 变化触发文件集合更新，distinctUntilChanged 后按最新集合切换。
5. 单文件先发布已有状态或 Compiling。doCompileInspectionKtsFile 取首个启用的 InspectionKtsBtaCompiler，否则用 CompileKt 的编译入口，写状态再发出。初次编译后的 signalsAfterInitialCompilation 仍可触发重新编译。编译器如何产出检查对象、每种文件事件对状态的具体影响还要向下追。

Rust 的 `crates/engine/src/tools/code/inspection_kts.rs` 和 `crates/inspection-kts` 有单独编译、运行及示例入口。单看这些入口无法证明 `crates/inspect` 在读取项目方案时会订阅动态检查。后者需要独立核对默认禁用、首值未到、编译中、替换和按作用域复制的语义。
