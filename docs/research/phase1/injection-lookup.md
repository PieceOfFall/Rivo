# 注入文件的查找与失效

IU-263.8311.190。intellij.platform.analysis.impl.xml 把项目服务 InjectedLanguageManager 绑定到 InjectedLanguageManagerImpl。[片段生成](javadoc-snippet.md)直接调用 getInjectedPsiFiles。[主检查](main-passes.md)中注入检查和局部检查另有枚举调用者。下面还区分按偏移查元素的 API，不能由某一条链使用注入推断所有引用都会自动改到注入文件。

## 扩展分派

* calcInjectorMap 先复制手动注册的同步 LinkedHashSet，28、31 取项目 multiHostInjector 扩展并追加。若 languageInjector 有扩展，再追加 PsiManagerRegisteredInjectorsAdapter。后者面向 PsiLanguageInjectionHost，遍历 DumbService 允许的旧式扩展，每次回调独立 startInjecting、addPlace 和 doneInjecting。两种扩展不能合成同一轮平级遍历。
* 按 elementsToInjectIn 声明的类保存数组。ClassMapCachingNulls.get 对实际运行类查并发表，空数组哨兵代表已查无结果。未命中合并本类、父类及所有接口的集合，最后按原始总列表过滤恢复顺序。processInjectableElements 只判断是否查到类映射。还没有调用注入器。
* processInPlaceInjectorsFor 在 28 查映射。若是宿主，61 要求 isValidHost。为本元素新建一个 InjectionRegistrarImpl，按序检查 121 的 isUsableInCurrentContext。135 执行注入器，142 读结果，首个非 null 即返回。IndexNotReadyException 跳过，其他 Throwable 在 167 重抛控制流异常，其余记错误。多个注入器共享此轮 registrar。
* getInjectedPsiFiles 在 22 先限定为有效宿主，39 用 loadTree 还原，62 枚举。回调 38 以对象身份比较每段宿主和还原的宿主，每段都加一对文件和宿主内范围。67 判空，空列表返回 null。故同一文件可能出现多次，JavaDoc 取第一对，非空时有首项。

## 找起点和向上查找

普通 enumerate 验证宿主文件，probeUp 传真。enumerateEx 接受调用方显式的文件和开关。非物理且原文件为自身时，要求能取得注入宿主，且宿主文件不能也是这种独立的非物理文件。InjectedFileViewProvider 直接排除。loadTree 对 DummyHolder 有额外恢复，用上下文起点平移范围，在上一层文件加载树后找相同类和范围，找不到仍用原对象。四参数 enumerate 只有缺文档或 171 isCommitted 为真时才在 181 探查。未提交时仍返回 true，不能据此判定已有注入。

`InjectedLanguageUtilBase.probeElementsUpInner` 在 ReadActionCache.allowInWriteAction 内执行。

1. 29 跳过不是文件系统项或注入宿主的普通叶。probeUp 为假则直接结束，为真则向上跳过只有一个子节点且未达以上两类的祖先。项目服务不能转为预期实现也结束。
2. 不越过宿主文件和目录。88 每轮查取消，语言 ID 为 EL 则停止。126 读取当前元素 INJECTED_PSI 的 Supplier。不存在、141 修改计数不符或 149 无效时在 160 重新运行注入器。167 将结果作为反向引用写到各注入文件视图，以免文件仍可达时结果先被回收。
3. 172 **先移到父元素**。任何非 null 结果都令本轮结束，包括缓存的空结果。对结果中的文件，235 要求 Place 每段有效，244 要求至少一段的整个宿主范围与起始元素相交，259 才通知访问器。TextRange.intersects 在边界相接时也为真。引用类结果只给 InjectedReferenceVisitor，另在 334、343 做同样检查。没有结果且 probeUp 为真才试父层。
4. 起点与当前不同并且允许向上或已有结果时，在 406 回填从起点到当前之前的每一个元素。非空内容用 SoftReference。未命中或 files 和 references 都为 null 时使用宿主文件的空 InjectionResult，本身是 Supplier，按全局 PSI 修改计数缓存。probeUp 为假的一次未命中不会把负结果回填到该元素。

## 版本和生命周期

InjectionResult 记录宿主文件 modificationStamp 左移 32 位再**加上** PSI 管理器的修改计数。复用时重算。files 非 null 则要求所有文件有效，否则 references 非 null 才逐项查 Place。缓存的文档列表另存于宿主的 INJECTED_DOCS_KEY，缺失时 putUserDataIfAbsent 创建并发列表。

手动注册及注销、两个扩展点变化、插件卸载前后触发 clearInjectorCache。清除类映射，对未释放的非默认项目逐个处理已打开文件，关闭其缓存窗口的相关编辑器并用 dropFileCaches 清除列表键。无效窗口的 clearCaches 单独把虚拟窗口的 view provider 置空，委托文件有效且有已缓存 provider 时，在注入锁下按窗口身份从各缓存宿主的列表中逆序删除。不可把窗口列表、元素上的结果和注入器映射视为同一个缓存。

## 按位置定位

findInjectedElementAt 委托 findInjectedElementNoCommit，排除编译 PSI 和已有注入视图。tryOffset 依 provider.getLanguages 遍历。记住第一个非空叶及语言，每种先尝试给定偏移，命中立即返回。偏移不为 0 且当前元素空或刚好从当前位置开始时，158 找同语言左侧一位。仅当左邻结束位置精确等于给定偏移时 189 用左邻尝试原偏移。205 返回的三元组第二项仍是本轮原元素。findElementAtNoCommit 无注入结果时，若首叶语言与基础语言相同则用已存叶，否则重新按基础语言查询。

findInside 用 probeUp 为真枚举。回调 54 用宿主绝对范围 cutOut 段内相对范围，58 的 grown(1) 保持起点只把长度加一，62 的 contains 是半开判断，故正常终点也能命中。70 只取已缓存文档，缺失就退出此次回调。87 映射到注入偏移，95 查元素，缺失时取整个注入文件，114 写 Ref。117 继续循环，后面的匹配可以覆盖。mightHaveInjectedFragmentAtOffset 只查已有宿主 PSI 与有效缓存窗口，不能用它代表完整搜索。

Rust 对照 `crates/java/src/resolve/injected.rs` 的 snippet_uses 按文件和引用起点记目标，snippet_view 通过 with_injection 构建局部视图。`injected/calls.rs` 的 SnippetCalls::document 按路径、文件哈希及起点分配持有者。需要分别比对宿主身份、注入文件复用和文档请求对后续搜索的影响。
