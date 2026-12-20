# 已载入的检查方案何时替换

IU-263.8311.190。这里只跟踪会改变[检查配置](profile-selection.md)的项目存储路径。`SchemeManagerImpl.loadSchemes` 返回前安装的订阅器、`SchemeFileTracker`、`StoreReloadManagerImpl` 和 `SchemeChangeApplicator` 是分开的调用环节。StoreReloadManagerImpl 使用同版 class 的 javap 结合 CFR 读取。

## 收到哪些变化

ProjectSchemeManagerFactory 创建的回调在非单测、或项目的 LISTEN_SCHEME_VFS_CHANGES_IN_TEST_MODE 明确为 true 时，向项目 VFS_CHANGES 添加 SchemeFileTracker。显式 provider 接管时此回调可缺失，详见[方案加载](profile-load.md)。

* after 跳过请求方为 SchemeManagerImpl 或等于 RELOADING_STORAGE_WRITE_REQUESTOR 的事件。本方法类型分派只有内容变更、创建和删除，不能把移动或属性事件直接当成其中一种。
* 内容变更必须 canRead、存在父目录且目录匹配，201 生成 UpdateScheme。普通文件创建检查 childName、父目录、产生的 VirtualFile 非 null，368 生成 AddScheme。普通文件删除检查文件名与父目录，494 生成 RemoveScheme，保存文件名。
* 父目录匹配优先用缓存虚拟目录的相等性，没有缓存则比较 ioDirectory 统一分隔符路径和 parent.path。目录创建或删除另要求末级名相等，再和 manager 的虚拟目录比较。创建后按子项次序对可读项发 AddScheme，删除发 RemoveAllSchemes。

## 汇总与调度

非空事件表交给项目 StoreReloadManager 服务。`registerChangedSchemes` 在 51 锁住 changedSchemes，71 按 SchemeChangeApplicator 创建 LinkedHashSet，81 addAll，释放锁后 101 才 scheduleProcessingChangedFiles。AddScheme 和 UpdateScheme 各自按类与文件比较，RemoveScheme 按文件名，RemoveAllSchemes 没有相同的数据类相等定义。

* 共享流 replay 为 1，溢出策略 DROP_OLDEST。阻塞计数大于 0 时 schedule 不发信号，解除阻塞时减至 0 才重新 tryEmit。`StoreReloadManagerImpl$1.invokeSuspend` 在 50、53 取 300 毫秒，59 debounce，85 collect。每次触发 doReload 仍会检查是否受阻与是否有变化，139 取 EDT，160 withContext。
* 基类 `doReloadChangedStorages$suspendImpl` 分别在两个锁里复制并清空 changedSchemes 和 changedStorages，148、216 为 clear。298 发批量开始事件，按方案管理器次序在 515 用 writeIntentReadAction 调 applicator.reload。单组失败经过 Result 和 721 getOrLogException，随后再处理存储变动。1066、1078 对正常和异常路径发批量结束。该 300 毫秒是安排重载的防抖时间，无法据此断言另一个检查请求开始时已经读到新方案。

项目服务还有 overrides=true 的 ProjectWithModulesStoreReloadManagerImpl。其 hasChangesToReload 在 110 调父类，有变化就短路，否则 227 询问 JpsProjectModelSynchronizer.needToReloadProjectEntities。doReloadChangedStorages 在 114 先执行上述基类流程，256 再检查项目实体，若需重载则 302、344 切 IO 继续。不能把整个模型重载结束当成入口必经的检查配置读取点。

## 事件归并与应用

1. `SchemeChangeApplicator.reload` 创建 isDuringLoad=false 的惰性 SchemeLoader，先在 19 运行 doReload，23 检查 loader 是否已初始化，有才在 40 apply。doReload 保留旧 active，27 调 sortSchemeChangeEvents。少于两项直接返回原集合。
2. 从末端反向检查。遇到 RemoveAllSchemes 时丢掉它之前的事件并结束扫描，保留该事件和后续事件。Add 或 Update 若文件名已在后到删除集合里就丢掉，否则记入已有新增或更新集合。Remove 若有同名的后到新增或更新就丢掉，否则记下删除名并设置存在删除标记。保留了普通删除才稳定按权重排序，删除类为 0，新增和更新为 1。不会把同一个文件名的 Add 和 Update 无条件合为一项。
3. 66 先调用各事件的 execute。RemoveAll 和 Remove 都断言 loader 未初始化。前者清虚拟目录缓存并移除可持久化方案。后者按外部 stem 加 manager 扩展名与事件文件名相等找首项，removeFirstScheme(false,...) 在 active 同一时清空 active，移除并增加计数，不另安排磁盘删除，移除成功通知 onSchemeDeleted。
4. Add 仅对有效文件 readSchemeFromFile。要求非目录、可读名称，用 contentsToByteArray 进入同一 [SchemeLoader](profile-load.md)。取消和控制流异常穿透，其余错误记日志并可返回 null。读到方案后检查管理器旧表是否已有同名非只读方案，冲突记警告。Update 的 execute 本身不读文件。
5. 对 Update，doReload 在 94 先验文件有效性，175 按外部文件名找已有项。207 的就地通知需同时支持 SchemeContentChangedHandler 和 LazySchemeProcessor，平台的两个 InspectionProfileProcessor 匿名子类均未实现前者。未就地处理且有旧项，在 232 按身份从 loader 列表及外部信息表撤掉，239 调 onSchemeDeleted。257 再读新文件。删除旧项在新文件读取之前，不能假定读取失败时原对象会自动保留。
6. 272 选择新的 active 候选。已有非空候选时不改。旧 active 非空时必须和 changedScheme 同一，旧 active 为空时须新方案非空且键匹配 pending。事件完成后有非空候选才在 308 设 active，323 onCurrentSchemeSwitched(old,new,false)。这里早于外层 apply。`removeUpdatedScheme` 只在 39、50 移除列表项和身份映射，没有像 checkExisting 的只读覆盖那样调小 newSchemesOffset。发布时按实际子列表触发 onSchemeAdded，不能给所有更新无条件补发新增通知。

Rivo 对照 `crates/inspect/src/profile.rs` 的 Profile::read，静态配置读取与上述跨事件的活动对象、待选键和异步替换有不同的生命周期。此处没有运行编辑场景，也没有推定应用级外部配置都会进入项目的 SchemeFileTracker。
