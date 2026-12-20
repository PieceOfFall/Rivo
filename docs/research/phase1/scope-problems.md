# problem 作用域怎样读到已有问题

IU-263.8311.190。[包作用域](scope-packages.md)在 PROBLEM 分支问 WolfTheProblemSolver.isProblemFile。实现的偏移 11、19 分别查普通问题表和外部来源表是否已有 VirtualFile 键，任一存在即返回 true。查询本身没有启动检查。以下是能改变该输入的代码，不能据此断言具体 MCP 请求一定调度了后台复查。

## 哪些文件能登记

WolfTheProblemSolverImpl.isToBeHighlighted 在阻塞读动作中遍历项目的 problemFileHighlightFilter，每项前检查取消，首个 true 即返回，全部不接受才为 false。静态 XML 找到 11 项。按或关系读取，单项拒绝没有否决其他扩展的作用。

* Java 的 DefaultProblemFileHighlightFilter 要求 FileIndexUtil.isJavaSourceFile 且 CompilerManager 没有把它排除。前者要求非目录、FileTypeRegistry 判断为 StdFileTypes.JAVA、FileTypeManager 未忽略，之后要求属于 JavaModuleSourceRootTypes.SOURCES 或 isInLibrarySource。SOURCES 是 SOURCE 和 TEST_SOURCE。isUnderSourceRootOfType 先按 ModuleSourceRootData 取集合，SourceRootTypeRegistry 用 rootTypeId 查到类型才比集合。
* Groovy、CSS、Less 分别调 FileTypeRegistry.isFileOfType。SassScss 检查 fileType 是 SASS 或 SCSS 对象。Kotlin 用 FileUtils.isKotlinFileType。JS 拒绝目录，要求 JavaScript 或 TypeScript 的类型表包含该类型，且既未被排除也不在库中。
* Spring 要求 XML、所在模块配置 Spring，再在读动作中要求找到 XmlFile 且 SpringDomUtils.isSpringXml。Maven 按文件名，接受 pom.xml、以 .pom 结尾、以 pom. 开头、pom-4.0.0.xml、profiles.xml 或 settings.xml。
* LSP 要求有客户端已打开该文件。ThinClientProblemsFileHighlighter 直接 true，其声明来自 intellij.platform.frontend.split.xml，不能推定本地进程必定启用。

CompilerManagerImpl 走 CompilerConfigurationImpl.isExcludedFromCompilation。loadState 只在存在 excludeFromCompile 子元素时调用 ExcludedEntriesConfiguration.readExternal。先清原集合，再按直接子元素读 url。缺 url 跳过。file 记单文件，directory 的 includeSubdirectories 用 Boolean.parseBoolean。LinkedHashSet 以类型、递归位和 URL 作等价条件，读取时缓存数组快照，增删清快照，实际发生增删时发通知，项目已打开则相应清构建管理器状态。

isExcluded 在 25 解引用 VirtualFilePointer，指向不存在的文件就跳过。40、49 的 file 分支只比文件相等。59、69 的递归目录分支调 VfsUtilCore.isAncestor(dir, file, false)，包含本身。非递归目录 78、90、93 只接收父目录相等的非目录文件。逐个处理，命中即停。

## 写入和失效

* weHaveGotProblems 只把非空且筛选通过的列表交 weHaveGotNonIgnorableProblems，后者也可独立调用，computeIfAbsent 后追加并排入检查队列。只有追加前为空才按有无外部问题通知 changed 或 appeared。
* reportProblems 对空集合在 32 清普通问题。否则 38 先筛选，拒绝时不替换旧表。接受时重建 ProblemFileInfo，累加问题、把 isSyntaxOnly 逐项或入 hasSyntaxErrors，125 put，169 入队。之前无普通问题且无外部来源在 190 通知 appeared。旧普通内容变化或已有外部来源在 208 通知 changed。ProblemFileInfo 比较问题集合及语法标志。
* reportProblemsFromExternalSource 也先筛选，在独立并发集合里存 source。首次有外部来源且无普通问题发 appeared，其他发 changed。clearProblemsFromExternalSource 用 compute 移除指定来源，空集合删除键。移除最后一个且无普通问题发 disappeared，其他发 changed。doRemove 只从普通表和同步保护的队列删文件，原先有普通记录则按是否仍有外部来源通知 changed 或 disappeared。
* WolfListeners 在 PSI 增删、替换、移动、属性和子项变化时仅重置相应文件普通记录的语法标志。VFS 删除和移动事件中普通文件收集去重再 doRemove，涉及目录则请求清无效文件。文件状态变更也触发后者。清理从普通表发请求，在协程读动作里查无效或不再满足筛选才 doRemove。插件卸载前合并两张表的文件名后调用同一 doRemove，该方法不会顺带清空全部外部来源。

## 后台复查的异常路径

WolfHighlightingPass.collectInformationWithProgress 要求 Registry 的 `wolf.the.problem.solver` 开启并得到具体实现。startCheckingIfVincentSolvedProblemsYet 要求项目打开，锁内复制队列，按有效文件长度之和设上限。逐项检查取消，文件无效或 orderVincentToCleanTheCar 返回 true 时 doRemove，仍有效才推进进度。

orderVincentToCleanTheCar 在文件不再满足筛选时清普通问题并返回 true。存在语法错误、项目已销毁、所选文本编辑器的缓存 PSI 对应该文件、找不到 PSI 或 Document 都返回 false。其余取 CodeInsightContext，在 162 进入附加高亮会话，对整个文档用 NauseousGeneralHighlightingPass。注意两处异常表。

1. 创建的 HighlightInfoHolder 使用空过滤器数组，add 遇 severity 身份等于 ERROR 时先写 AtomicReference，再抛 StopAnalysisException，其余交父方法。该异常继承 RuntimeException 并实现 ControlFlowException。该 pass 自己的 collectInformationWithProgress 对区间 [8,13) 指向 16 捕获 StopAnalysisException，随后 17 返回。
2. 外层 orderVincentToCleanTheCar 的区间 [116,165) 指向 168 捕获 ProcessCanceledException，只有进入这里才在 172 检查 AtomicReference。非空时创建单条 ProblemImpl，在 204 调 reportProblems，此分支返回 false。附加会话**正常返回**时 165 直接跳到 209，211 清普通问题，215 返回 true。不能由看到错误写入临时引用推定一定保留普通问题。

`crates/inspect` 需要区分已保存问题、外部来源标识、队列、语法标志和本轮请求的结果。静态读写链不证明本次启动过后台 pass，也不修改[两个 MCP 入口](lint-entry.md)的实际分析范围。
