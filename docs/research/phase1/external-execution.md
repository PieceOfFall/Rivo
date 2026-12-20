# 外部检查的输入、工作线程和结果

IU-263.8311.190。[六个主检查工厂](main-passes.md)中的 ExternalToolPassFactory。静态扫描发行包 extensions 的 [19 条 externalAnnotator 声明](external-annotators.tsv)，14 个实际类，加上父类共检查 19 个 class。用消除泛型后的 JVM 方法描述符，在父链查找 collectInformation(PsiFile)、doAnnotate(Object)、apply(PsiFile, Object, AnnotationHolder)、getPairedBatchInspectionShortName 的首个实例实现。表中包含编译器桥接方法，配对名逐个核对返回指令。表按语言排版，不代表插件执行次序。

## 两次筛选

1. createMainHighlightingPass 要求文件文本范围非 null。externalAnnotatorsDefined 遍历视图的语言，传入各语言和**原文件**，任意一项 allForFile 非空就构造全范围、editor=null 的 pass。ExternalLanguageAnnotators.allForFile 在 20 查语言、祖先、匹配元语言及 ANY，27 取 daemon.externalAnnotatorsFilter，39 移除任一过滤器 isProhibited 的项。该发行包静态 XML 中没找到这一过滤器的实现注册。
2. collectInformationWithProgress 在 45 取当前项目 profile，54 查文件的自定义包装函数，有则 76 改取包装器的 profile。89 按视图的 allFiles 遍历 PSI 根，126 要求 shouldInspect，135 排除仅基本高亮的根。150 用**各根语言与根文件本身**重算 allForFile。
3. 配对名为 null 保留。否则在过滤 lambda 13 查显示键，缺键则略过，非单测时 50 还调 processError。62 调 profile.isToolEnabled，用原文件。配对的四个短名为 KDocUnresolvedReference、AirWorkflowAgent、JavadocHtmlLint 和 ShellCheck。其他实现沿父链返回 null，仍可能在内部自行判断启用状态。
4. 非空列表按根进 HashMap，候选总数作进度上限。根的 entrySet 迭代顺序不由 allFiles 保证。234 读取文档与上下文的 wasErrorFound，但主路径 240 取得的 editor 为空。346 逐项检查取消，355 用无文件实参的 isUsableInCurrentContext 检查 dumb 资格。376 调单参收集，不走 390 的带 editor 与错误标志的重载。例如 WorkflowAgentAnnotator 只覆写三参，单参的 ExternalAnnotator 缺省返回 null。
5. 仅非 null 结果追加 MyData(annotator, psiRoot, collectedInfo) 到同步列表。收集吞掉 IndexNotReadyException，其他 Throwable 交 processError，444 对进入可用分支且正常走到末尾的项推进进度。457 记文档修改戳，481 交[合并队列](external-queue.md)。此处即使没有收集到数据也会排队。

## 处理与失效

* ExternalToolPass$1.run 在 8 比较修改戳、21 查项目释放。只有均通过才 64 用新 daemon 指示器执行。lambda$run$0 在 13 用 runChangeAware 包住 doAnnotate。54 临时装入文档监听器，文档变化时取消当前进度指示器，67 与 79 对应正常和异常移除监听。没有把这个监听器留到应用阶段。
* 按收集列表顺序逐个 doAnnotate。23 以根 PSI、batchMode=false 与注解器建 AnnotationSessionImpl 及 AnnotationHolderImpl，先向 MyData 写入 holder，再调插件 doAnnotate 写 annotationResult。两个字段均 volatile。IndexNotReadyException 留空，其余 Throwable 交 processError。
* lambda$run$0 在 23 进入 ReadAction.runBlocking。内部 0 检查取消，8 再比修改戳。通过后 18 才 doApply，25 才 doFinish。doApply 跳过无结果和 20 已失效的根。40 经 AnnotationHolderImpl.applyExternalAnnotatorWithContext，14 设置当前元素为根，27 调插件 apply。这里捕获 Throwable 交 processError，没有前两步的单独 IndexNotReadyException 分支。apply 已经加入的注解不会自动回滚。
* processError 的 28 调 Logger.shouldRethrow。当系统属性 idea.log.rethrow.ce 为字符串 true（默认）且属于 ControlFlowException 或 CancellationException 时，执行 RuntimeException 强转并抛出。其余按插件类构造 PluginException，附 root_path.txt 记录虚拟路径或根名。doFinish 本身没有同样的逐注解器异常处理。

## 发布与等待

doFinish 从同步列表展平各 holder，null 作为空，按顺序用 annotator、annotation 和文档[构建高亮](external-highlights.md)。32 收成列表，47 获取或创建文档 markup model，83 以整个 PSI 文件范围进入高亮会话。回调中 11 发布到受限范围，42 按文档、上下文、pass ID 和会话指示器标记最新，之后才把**本次列表**赋给 volatile myHighlightInfos。普通 applyInformationWithProgress 为空。文档已变更或项目已释放可直接结束而不发布。队列拒绝另有直接调用 doFinish 的路径。

开始时列表为空。工作项 run、setRejected 都在 finally 置完成标志。getInfos 取当前墙钟加 60 秒，在未完成时 24 检查调用方取消，28 调 TimeoutUtil.sleep(1) 捕获 InterruptedException，31 让出线程，34 起比较当前墙钟，严格超过才退出。读取当时的 volatile 列表，不在这里取消任务、生成超时问题或设置 MCP timedOut。外层是否取消、丢弃或返回见[请求处理](lint-entry.md)。

Rust `76d1a4b` 应区分 `crates/inspect/src/lib.rs` 的生产者筛选、`crates/engine/src/tools/code/inspection.rs` 的输出与超时。JavadocHtmlLint 是否运行、通用 ESLint 内部拒绝与外部程序退出均要另沿各自实现判断。此处未运行外部程序。
