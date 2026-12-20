# 文件检查 · 从请求到主检查及响应

**范围**为 IU-263.8311.190 的两个 Java 文件检查入口。跟踪止于 DaemonCodeAnalyzerImpl.runMainPasses 的调用边界，内部各分析器另行复核。MCP 工具归档 SHA-256 前缀为 1c6966fad65d，公共 MCP 代码为 169559e1c6f7，协程集合实现为 de094a1a63a5。以下指令偏移来自该构建的 JVM 方法，不能按反编译后文本的行数查找。

## 入口分流与校验

| 参数 | AnalysisToolset.get_file_problems | AnalysisToolset.lint_files |
|---|---|---|
| 文件 | filePath 包装为单元素列表 | files 保持输入次序 |
| 默认严重度 | errorsOnly 默认为 true，传 error。false 传 warning | min_severity 默认为 warning |
| 默认 timeout | 10,000 ms | 120,000 ms |
| 内部开关 | collectLintFiles 的 useBatchTimeouts 默认 false | 显式 true |
| 消费 | 读取第一个保留下来的文件并转为旧格式 | 发送批量统计后返回整个结果 |

两条路径调用 AnalysisToolset.collectLintFiles。该处先调用 LintFilesRequestSupportKt.prepareRequestedLintFiles，再调用 LintMinSeverity.parse，最后创建预算。文件校验、严重度校验都发生在内部 withTimeoutOrNull 之前。

1. 空列表直接失败。按输入顺序 trim 每个字符串，任意空路径都会使整个请求失败。RequestPathValidationSupportKt.resolveExistingRegularFileInProject 调用 Fs_utilKt.resolveInProject，项目根 resolve 后 normalize，默认检查是否位于项目目录集合。projectDirectories 合并规范化的项目根和项目基础目录再去重。读基础目录失败时保留项目根，取消异常继续抛出。检查使用 Path.startsWith。Rivo 的权限校验须保留。
2. 不存在与非普通文件分别报 File not found 和 Not a file。按相对路径放入 LinkedHashMap，重复项保留第一份 RequestedLintFile，包含原始去空白的请求路径、相对路径和解析路径。检验在去重之前执行。
3. LintMinSeverity.parse 对输入 trim 后按 Locale.ROOT 转小写。warning 对应 WEAK_WARNING，strong_warning 对应 WARNING，error 对应 ERROR。其他输入失败。外部名称与内部级别不能直接等同。
4. LintFilesCollectorRequest 保存完整文件记录、相对路径列表和最低高亮级别。完成路径集合和有输出文件的结果表分别创建，两者均可并发写入。

## 等待、预算与执行

1. 批量分支进入 LintFilesAnalysisSupportKt.createLintFilesBatchTimeouts。预留量取 timeout 整除 20 后限制到 50 至 5,000 毫秒。分析时长为 timeout 减预留量，最低 0。JVM 使用有符号 Int 运算，极端溢出未做实测。以 System.currentTimeMillis 加上分析时长作为批次截止时间。LintFilesTimeoutContext 的单文件上限默认为 20,000 毫秒。单文件入口不创建这个上下文。
2. AnalysisToolset.collectLintFiles 在分析时长或单文件原始时长内调用支持层。LintFilesAnalysisSupportKt.collectLintFiles 先读项目服务的收集器替代项，有值时转交该函数。默认路径在偏移 423 进入 Analysis_utilKt.awaitExternalChangesAndIndexing。LocalFileSystemImpl 标记待检查文件，选择脏的项目基础目录，必要时提交 RefreshQueue 并等待。切到 EDT，在写操作中 commitAllDocuments，等待 DumbService.runWhenSmart。进入该路径时外层时限已在计时。
3. prepareLintFiles 按 NIO 路径查 VirtualFile，保留未命中的下标，批量 refreshPaths 后仅复查这些位置。复查仍失败则报告工具错误。准备完成后获取 InspectionProjectProfileManager.currentProfile。collectLintFileResults 取得项目和应用服务，使用平台 CollectionsKt.forEachConcurrent 的默认并发度，来自 Runtime.availableProcessors。
4. 每个 collectLintFileResult 先在 readAction 内取得上下文。VirtualFile 失效、找不到 PSI 文件、ProblemHighlightFilter.shouldProcessFileInBatch 拒绝对应三种未分析原因。后者按扩展点顺序调用 shouldProcessInBatch，首个 false 即终止。未取到 Document 时抛出工具错误。可分析状态保留 PSI 文件与 Document。测试替代项可在主检查前拦截或替代运行器。
5. runLintMainPasses 偏移 177 和 371 取得并锁住项目服务 LintFilesAnalysisSupportState.mainPassesMutex。等待锁的时间消耗批次外层预算。取得锁后，偏移 508 才按当前时间算单文件预算，取截止时间减当前时间的非负值与单文件上限的较小者。没有余量时直接返回空值，单文件内部 withTimeoutOrNull 到期也产生空值。调用方在偏移 1058 转为文件级超时。未创建批次上下文的入口在同一把锁内直接运行，只有外部时限。正常返回和异常退出都释放锁。
6. runLintMainPassesLocked 的 119 至 130 设置最多 100 次尝试。每次首先确保协程活跃。supervisorScope 内启动尝试任务并注册写操作监听器，检查已经在等待的写操作。写操作可以取消当前指示器。捕获 ProcessCanceledException 后再次检查协程。仅当 cause 为空或运行时类型恰为 Throwable 才走可重试分支。由写操作取消或仍有写操作等待时先等待写操作完成，否则进入下一次尝试。每轮释放监听器，次数用尽时抛出最近一次取消异常，缺失时新建取消异常。
7. runLintMainPassesAttempt 以整个文档范围建立会话，连接协程任务与进度指示器，设置最低级别，临时使用零自动重解析延时和本次检查配置，调用 DaemonCodeAnalyzerImpl.runMainPasses。主检查的结果是一个高亮信息列表，文件级超时的空值与没有问题的空列表语义不同。

## 聚合和顺序

* createLintFileResult 按传入序列过滤，并不重新排序。过滤器在偏移 8 至 18 比较 HighlightSeverity.myVal，大于或等于阈值保留。createLintProblem 从高亮起始偏移、文档行首和行尾计算 1 基的行和 UTF-16 列。行文本包含前导空白，不含行终止符。严重度取 [HighlightSeverity.getName()](severity-registry.md) 的内部名称，inspectionId 取 getInspectionToolId，可缺失。description 为空引用时回退为空串。
* AnalysisToolset.collectLintFiles 的完成回调先登记路径。仅当问题非空、文件超时为真或存在未分析原因时，才对结果表执行 putIfAbsent。最终按请求去重后的次序读取结果表。批次未在时限内结束，或已完成的不同路径数小于请求数，才设置 more。已经返回文件级超时仍属于完成路径。
* 单文件入口取第一项。未分析原因转为工具错误。缺少结果项时使用传入的 filePath、空错误列表，超时回退到 more。有结果时路径来自该项，逐条 toLegacyFileProblem，保留 severity、description、line、column，将 lineText 改为 lineContent，移除检查 ID。timedOut 优先取文件项的非空值。

## 对照输入和分歧

独立的 entrybranches 项目使用 JDK 21、Java 17，包含互相调用及重载、未解析变量、无诊断的空源文件、普通文本和二进制输入。下表序号固定在 120 项独立录制中，均为 1 基。用于比较的 Rust 版本为 57b1050。保留工具错误和时序相关差异。

| 序号 | 分支与观测 | Rust 中最先可见的不同 |
|---|---|---|
| 1 至 13 | Graph 的警告级检查 4 条，默认只查错误为 0 条。Issue 默认 1 条，包含告警为 4 条。空白路径失败，首尾空白与路径中的点能正常处理。目录、缺失文件、二进制文件分别报错 | [file](../../../crates/engine/src/tools/code/inspection.rs) 先调用 resolve_uri，未按同样方式清理空白。二进制错误文本不同。Issue 错误在高亮层继续追踪 |
| 14 至 17 | 空源文件不占结果项。交换文件、附加重复项与父目录片段后按首次出现顺序返回。二进制文件缺 Document 时整个批次失败 | [Analyzer.batch](../../../crates/inspect/src/lib.rs) 把普通错误转为单个未分析项 |
| 18 至 28 | 混合大小写且带空白的 strong_warning 成功。错误级仅保留 Issue 的 1 条。路径缺失和非法最低级别并存时先报文件缺失 | Severity.minimum 直接匹配字符串。[batch](../../../crates/engine/src/tools/code/inspection.rs) 在级别校验之前也先检查路径 |
| 29 至 42 | 分别以负一、零、1、49、50、51、2,000 毫秒测试两个入口。前六组的批量为空且 more 为真，单文件为空且 timedOut 为真。最后一组均有内容。正数超时结果受负载影响 | [Engine](../../../crates/engine/src/lib.rs) 对负值和零在分派前返回错误，两个入口缺省都为 120,000 毫秒。Analyzer.batch 顺序处理并共用 Budget，另有 1,000 文件及 5,000 问题的资源上限 |

完整响应一致数为 get_file_problems 9/20、lint_files 8/22。这些输入特意检查异常边界。首录仍采用[原六项目](inputs.md)。尚未完成的对照包括写操作真实打断、索引失效与恢复、多个请求间锁争用、排除目录、带自定义检查配置的文件和各高亮阶段的产出次序。资源与取消保护应保留，不能为了复现而取消项目边界。
