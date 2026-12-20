# 单文件分析缓存的读取与失效

IU-263.8311.190。[源码推断](source-inference-index.md)的 ContractInferenceGist 走 PsiFileGist。`BytecodeAnalysisGist` 的 `BytecodeAnalysisIndex` 使用 `ClassDataIndexer.FINAL_VERSION`、`EquationsExternalizer.INSTANCE` 和 ClassDataIndexer，直接走 VirtualFileGist。两者通过 Application 取各自服务。`intellij.platform.lang.impl.xml` 将 GistManager、GistStorage 绑定到 GistManagerImpl、GistStorageImpl。

## 文件、文档和缓存值

`newPsiFileGist` 包一层 `PsiFileGistImpl`，其下同样注册 VirtualFileGist。`newVirtualFileGist` 已看到同名实例时抛错，按 id 使用 computeIfAbsent。存储层对同 id 校验版本和序列化器对象身份。

* `PsiFileGistImpl.getFileData` 在 8 断言读访问。12 若视图的虚拟文件不属于 NewVirtualFile，或缓存文档存在且尚未提交到 PSI 或尚未保存，就在 40 取文件上的 CachedValue，键按 gist id 创建，依赖文件和全局 reindex 计数。否则 50 清该内存键，69 走持久化路径。
* 两条路径需要计算时均从项目和虚拟文件重新取 PSI。`getPsiFile` 在 23 查文件。若是未加载内容的 PsiFileImpl，只接受 LanguageFileType，从视图内容、类型、虚拟文件和名字创建新的 PSI，仍是 PsiFileImpl 时设置原文件。其他情况直接取找到的 PSI。没有 PSI 时计算器返回 null。
* `VirtualFileGistOverGistStorage.getOrCalculateAndCache` 在 11 断言读访问，16 检查取消。文件没有 VirtualFileWithId 时只能直接计算，不持久化。51 取得预期戳，64 读取项目记录。73 以 `hasData` 判断命中，值为 null 也可命中。读 IOException 记录错误。未命中且有计算器，在 107 计算，用之前取得的戳在 121 保存并返回。`getUpToDateOrNull` 不传计算器，未命中返回空 supplier 引用。保存失败时取消继续抛出，其他失败记录错误，下次可以再计算。

## 持久化与版本

`GistStorageImpl.GistImpl` 的文件属性键是 id 和指定版本加一。项目键为 locationHash，无项目为空串。读写使用同实例的可取消读写锁。

* `getProjectData` 在 40 读属性，92 顺序取记录，143 找当前项目。属性或记录缺失给 empty。戳不符在 166 给 outdated，符合才读外部内容或用内联载荷，在 221、340 给 valid。`GistData` 保留 hasData 与 stamp 两个字段，空记录戳为 -1，valid 和 outdated 拒绝 -1。存储可明确表示命中的 null。外部文件缺失、头不完整和未知载荷类型进入 IO 失败路径。
* `putProjectData` 读取原记录，178 移除本项目旧项并记住其外部后缀，末尾追加新项，236 重写属性，278 依次保存。每项含项目标识、整数戳和类型字节。0 表示 null，1 是内联，2 存单独文件的后缀。修改的非空项先序列化，大小小于等于 `idea.gist.max-size-to-store-in-attributes` 时内联，默认 51200 字节。超过才按 VFS 创建时间、文件 id 和后缀存储，可复用原后缀。改回 null 或内联时清理原外部载荷。读写均保留取消异常，其他 Exception 包为 IOException 并在 finally 解锁。

## 戳和批处理

`GistManagerImpl.getGistStamp` 在 26 取全局 reindex 次数，31 取文件修改计数，以 Java int 运算组合。定义 `h(x)` 为 x 乘 -1640531527 后与其无符号右移 16 位异或，`mix(x,y)=h(h(x)+y)`。59 返回 `mix(mix(Long.hashCode(fileModificationCount), reindexCount), mix(fileInvalidations, 2))`。文件失效次数从虚拟文件用户数据取，缺省零。`GistModificationTracker` 先取 int 绝对值再转 long。

`invalidateData()` 递增全局计数并写 `file.gist.reindex.count`。带文件重载只递增该文件原子计数。两者随后请求在写操作中清各打开项目 PSI 缓存。没有合并请求时按 nonModal 调度，否则送到间隔 500 毫秒且新增时重启计时的队列。合并 token 只完成一次，最后一个结束时要求 flush。

同一 XML 还把 `GistManagerImpl$MyBulkFileListener` 挂到 BulkFileListenerBackgroundable。`after` 只看 name、encoding 属性变化。没有则退出。33 比较整批事件数，达到 100 在 142 全局失效。较小批次只保留符合事件的非空文件，含目录在 93 全局失效，否则 132 逐项增加文件计数。这里调用内部计数函数，没有直接调用两种公开的 `invalidateData`。

Rivo 对照 `crates/java/src/index/cache.rs` 的 Unit 缓存按路径查并核实内容哈希和反序列化后的哈希，`crates/classpath/src/checks/index.rs` 保存目录与 FileStamp，`crates/java/src/navigation/java_doc/expressions.rs` 有本次查询的语法树。三处的缓存对象和生命周期应分开核对。需要保证工程隔离、失效、空值和取消的可见语义，无须复刻 IDEA 文件属性的物理布局。
