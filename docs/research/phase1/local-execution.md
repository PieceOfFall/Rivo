# 局部检查从会话到增量结果

IU-263.8311.190。承接[主检查](main-passes.md)与[工具筛选](local-tools.md)。这里是 InspectionRunner.inspect，区别于 InspectionEngine.inspectElements 的独立调用链。数值为方法内字节码位置。

## 进入会话

1. LocalInspectionsPass.collectInformationWithProgress 使用同步列表 fileInfos。原有 myInfos 初始化为空列表。只有第一轮包装器非空才运行检查。lambda$collectInformationWithProgress$0 创建 InspectionRunner，传检查注入、isOnTheFly=true、isDumbMode()、进度、忽略抑制、profile 包装器和并发抑制表。88 调 inspect，传 session 的 minimumSeverity、addRedundantSuppressions=true 和三个回调。这里并未将 MCP 的 errorsOnly 直接当成访问器开关。
2. TextEditorHighlightingPass 只有 collectInformation 的 31 给 myDumb 写入 DumbService 状态，isDumbMode 在 1 只读该字段。主路径在 smart 读动作内新建 pass，直接调用 doCollectInformation，绕过这个写入点。故本入口传给 runner 的该字段为 JVM 初始 false。工作线程另有动态检查。
3. inspect 在 35 要求进度环境。按根取节点列表并按语言过滤后，328 的 finalPriorityRange 若没有分区用原优先范围，否则取首个分区实际 priorityRange 并与其余逐次 union。465 调 InspectionEngine.withSession。LocalInspectionToolSession 构造参数依次是文件、最终优先范围、限制范围和最低级别。可选用户数据本次为 null。各工具共用这个会话。

## 建立上下文

lambda$inspect$7 顺序遍历已按语言过滤的包装器，42 是启用谓词的分支。通过后取实际工具，分别创建 AtomicInteger、ToolStampInfo 和 InspectionProblemHolder。111 调 InspectionEngine.createVisitor。

* createVisitor 在 29 先问工具 isAvailableForFile，否就给 EMPTY_VISITOR，51 调含 session 的 buildVisitor。上述步骤抛错时 63 重抛控制流异常，其他包装为关联工具类的 PluginException 并记录，回退空访问器。返回 null 或实现 PsiRecursiveVisitor 会报告错误，没有自动将其换成一个递归遍历器。
* LocalInspectionTool 缺省允许文件，三参数 buildVisitor 转两参数，后者构造 PsiFileElementVisitor。提示仅接受 PsiFile。在 visitFile 调 checkFile，非空数组中逐项注册非空描述符，空项记插件错误。inspectionStarted 和 inspectionFinished 的默认实现为空。
* 121 与 EMPTY_VISITOR 按对象身份比较，相同则不建上下文，也不触发 started 或 finished。其余 135 调 inspectionStarted。146 按 runForWholeFile 选择 inside，159 只对 inside 做历史优先级调整。166 独立选择 outside。197 取访问器接受的 PSI 类型，204 建上下文，213 加入 init。228 按历史耗时对 init 排序，274 才调用 JobLauncher.processConcurrentlyAsync。工具的启动顺序、提交顺序、结果写入顺序须分开。

## 每个任务

executeInImpatientReadAction 记录当前是否 impatient reader，在 AstLoadingFilter 默认禁止加载的块内仅明确允许当前 PSI 文件。原为 impatient 时用 executeByImpatientReader 包裹。两条路径均使用 tryRunReadAction，失败抛 ProcessCanceledException。

lambda$inspect$9 在 1 重新查工程的 DumbService，8 比较 runner 的状态。不同就从该读任务返回，不执行两批访问和 contextCompleted。相同则 25、44 分别为两批节点创建 InspectionVisitorOptimizer，28 处理 inside，47 处理 outside，54 结束上下文。processContext 由 88 的 acceptElements 驱动，96 将控制流异常向外传播，103 报告其他 Throwable。catch 包住本次列表的访问调用，不能当成对失败节点自动重试。

## 报告问题

InspectionProblemHolder.visitElement 在 20 调 element.accept(visitor)，27 调 reportAddedDescriptors。InspectionRunner.contextCompleted 先记完成时间戳，再于 88 调 inspectionFinished(session,holder)，95 用 HighlightInfoUpdaterImpl.FAKE_ELEMENT 重报新增项，100 执行结束回调。开始阶段添加的项可在第一次节点回调一起送出，结束阶段添加的项也能进入结果。

* registerProblem 读描述符的 PSI 元素。元素非空且不属于当前视图时，32 从自身向上找 ExternallyDefinedPsiElement，44 取 problemTarget，非空时 60 重定向并返回。ProblemsHolder.isInPsiFile 以实际文件存在且两个 view provider 同一为条件。redirectProblem 用去 HTML 的描述、系统无关路径、原起点和文件名构造本地化模板，在目标上保留高亮类型和 onTheFly，quick fix 传 null，重新 registerProblem。
* 跨视图且无重定向时，onTheFly 分支在 165 记插件错误，正常从记录调用返回后仍到 170 saveProblem。元素为 null 的描述也能进入保存路径。15 在锁下追加到 ProblemsHolder 的 ArrayList，47、53 根据该工具在文件上的 **profile 级别**更新时间戳。按 ≥ ERROR、≥ WARNING、其余三类分别只记首个时间。此时还没有把描述转换成最终严重度。
* reportAddedDescriptors 读新旧数量，相等仍送空列表。否则 42 取原结果列表的 subList(oldCount,newCount)，更新计数，69 将本批描述、holder、当前访问节点和工具短名交给回调。描述符的锚点可以与访问节点不同。

## 发布和顺序

LocalInspectionsPass.lambda$collectInformationWithProgress$1 在 60 取各描述符自己的 PSI 元素，非空才在 160 转换。每次输出在 holder.toolInfos 的锁内既加入 HashSetQueue，也加入本批 ArrayList。后者不以队列的 add 返回值为条件。197 即使无结果也通知 updater.psiElementVisited，208 才在本批容器存在时向同步 fileInfos.addAll。上下文结束回调只复制 toolInfos 用于日志，不会重新按工具拼一次 fileInfos。

主路径使用 EMPTY updater，跳过只在 HighlightInfoUpdaterImpl 分支执行的 removeHighlightsForObsoleteTools 和 removeWarningsInsideErrors。runner 内部依旧会另取项目的 updater 读写历史统计。成功返回后 myInfos 指向 fileInfos，getInfos 给只读视图。inspect 返回的上下文列表顺序为初始、冗余抑制、注入三组，该列表与高亮的实际回调顺序不是同一顺序。并发返回 false 时 284 抛 ProcessCanceledException。派生调度和真正的描述符转换需要各自核对。

Rust 对照 `76d1a4b` 的 `crates/inspect/src/lib.rs` 中 Analyzer::check、`crates/inspect/src/source.rs` 中 Collector::source 及 `crates/engine/src/tools/code/inspection.rs` 的入口。比较时要分别保留进入 visitor 的声明、追加的描述符、转成的高亮和最终阈值过滤结果。以工具开始顺序对最终诊断重排无法从本调用链得到依据。
