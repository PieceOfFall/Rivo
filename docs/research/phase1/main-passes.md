# 两个检查入口如何取得主检查结果

[检查入口与输出](lint-entry.md)中的 `runLintMainPassesAttempt` 把文档、PSI 文件和进度指示器交给 `DaemonCodeAnalyzerImpl.runMainPasses`。以下为 IU-263.8311.190 的静态代码路径。按同版 REA 归档清单定位类，用随包反编译器查调用关系，用 `javap -p -c -l` 对照分支与异常表。数字偏移相对于指定 JVM 方法。静态扩展声明包含可能未加载的插件。

## 从注册到列表

1. `runMainPasses` 要求后台线程、本项目文件和 daemon 进度上下文。先标记所有文件为脏，`stopProcess(false, …)` 在 64 暂停后台进程，75 取消旧检查。之后的 try 块建立空列表，虚拟文件为空或 105 判定为二进制时无检查。正常和异常退出分别在 221 和 234 调 `stopProcess(true, …)`。
2. `DumbService.runReadActionInSmartMode` 在 129 进入读操作。`lambda$runMainPasses$0` 的 12 调注册器的 `instantiateMainPasses`，输入为当前文件、文档及空的 `HighlightInfoProcessor`。注册器通过扩展点注册工厂，冻结时把注册信息放在以 pass ID 为下标的数组里。主检查循环只取实现 `MainHighlightingPassFactory` 的项。普通编辑器里用于规定前后依赖的两个 ID 数组没有进入这条调度链。
3. `TextEditorHighlightingPassRegistrarImpl.instantiateMainPasses` 在 37 新建 `HashSet`，43 取冻结数组，49 取文件的代码上下文。按数组索引走，跳过空槽和不满足接口的工厂。107 构造主检查，空返回跳过。非空时 123 设上下文，130 加入集合，140 设置 pass ID，155 从集合构造 `ArrayList`。检查的基类及下列具体类没有用 pass ID 重写 `equals/hashCode`。因此构造顺序、列表次序和完成先后三者须分别保留，不能从注册 ID 推出最后的块顺序。
4. 同一 lambda 在 28 交给 `JobLauncher`。每一项在 `lambda$runMainPasses$1` 的 2 直接调 `doCollectInformation(progress)`，正常返回 true。读操作返回之前就已发起收集。返回列表后，在外层 `runMainPasses` 的 172、175 逐项 `getInfos`、`addAll`。取消异常重抛。此处没有按消息、位置、严重度或检查 ID 排序或去重。

## 六个主工厂

从发行包 44 项 `com.intellij.highlightingPassFactory` 声明追到实现，复核父类、接口、`createMainHighlightingPass` 方法以及内部类。六类满足接口。动态 ID 表示注册时传入 -1。此表只说明被调用的前提，不推定每个文件都产生六组结果。

| 工厂 | ID | 主检查的专用分支 |
|---|---|---|
| GeneralHighlightingPassFactory | 4 | 限制范围取整个 PSI，优先范围取整个 Document。更新全部，运行 annotator、visitor、错误元素处理，`batchMode=false`，editor 为空，updater 为空实现。 |
| LocalInspectionsPassFactory | 7 | 限制范围取 PSI 文本范围，优先范围是 `EMPTY_RANGE`。忽略已抑制的项、检查注入 PSI，使用空 updater。 |
| ExternalToolPassFactory | 8 | 文件有文本范围，且 view provider 至少一种语言经 `ExternalLanguageAnnotators.allForFile` 得到非空列表。没有 editor，实际执行再筛一次。 |
| InjectedGeneralHighlightingPassFactory | 14 | 起止与优先范围均用整个 Document，无局部调整范围，完整更新，运行 annotator、visitor 和错误元素处理，非批量模式。 |
| ChameleonSyntaxHighlightingPass.Factory | 动态 | 两范围都取整个 Document。依次访问优先区和其余区中可延迟解析且非文件根的节点。 |
| LspHighlightingPassFactory | 动态 | 有虚拟文件即构造无 editor 的实例。主工厂不沿用编辑器创建路径的修改戳判定。 |

## 并发、取消与发布

`JobLauncher.invokeConcurrentlyUnderContextProgress` 调 `JobLauncherImpl.processConcurrentlyAsync` 并传空的并行回调。`processImmediatelyIfTooFew` 在元素数至多一、并行度至多一或当前有写权限时直接顺序处理，处理器返回 false 即停。并行分支继承优先级和当前索引访问模式，记录当前是否持读锁及是否须快速放弃读锁。块长取 1 和元素数整除并行度的较大者，按此分块，余数并到第一块。

各 `ApplierCompleter` 共享处理标记、异常引用和未能取得读权限的子任务列表。先 fork，再由调用线程协助执行并轮询等待，期间检查取消。`completeTaskWhichFailToAcquireReadAction` 把未取得读权限的任务放回读操作处理。处理器主动终止可返回 false。不能取得读权限的异常重抛。遇到取消先检查外层进度和当前上下文，再重抛保存的异常，无外层取消和保存异常时可返回 false。`runMainPasses` 未使用 launcher 的布尔返回值。异常和布尔返回对后续合并的影响不同。

`ProgressableTextEditorHighlightingPass.doCollectInformation` 在 12 检查取消，26 取 session 的进度对象，32 按引用比较，只有相同才在 37 进入具体收集。不同会跳过本副本。文件存在时正常及异常路径在 79、94 做 `sessionFinished`。LSP 自己实现 `doCollectInformation`，不能把上述守卫直接套到它上面。

| 具体收集者 | 发布给 `getInfos` 的列表 |
|---|---|
| GeneralHighlightingPass | 同步列表。`lambda$collectInformationWithProgress$8` 在 89 逐个 `add`。多个来源共享这个接收点。 |
| LocalInspectionsPass | 初始空列表。`lambda$collectInformationWithProgress$1` 在 208 将一组转换后的结果 `addAll` 到文件列表，`$0` 在 96 发布该列表。读出为不可变视图。 |
| InjectedGeneralHighlightingPass | 借助并发集合记录注入文件的 view provider。`lambda$collectInformationWithProgress$4` 在 50 按组追加，另有自己的同步边界。 |
| ChameleonSyntaxHighlightingPass | `InjectedLanguageFragmentSyntaxUtil` 创建擦除标记与语法属性高亮，按收集列表复制。`INJECTED_LANGUAGE_FRAGMENT` 的级别为 INFORMATION 的 10 减 2 再减 2，即 6，低于 WEAK WARNING 的 200。不能把语法着色当作解析错误。 |
| LspHighlightingPass | 跳过 `VirtualFileWindow` 或尚无 group ID 的情形。对持有该打开文件的 client，按其定制项取诊断、语义标记与文档链接缓存。`LspHighlightingApplier.collectHighlightInfos` 的列表赋给字段，同时还更新编辑器标记及报告错误。 |
| ExternalToolPass | 初始空列表，异步结束时替换。取列表时另有等待与取消逻辑，见下。 |

## 外部注解器何时有结果

* `ExternalLanguageAnnotators.allForFile` 先取语言及通用扩展，再剔除被任意 `ExternalAnnotatorsFilter.isProhibited` 拒绝的项。`ExternalToolPass.collectInformationWithProgress` 取项目当前 profile，存在文件自定义 wrapper 时用包装后的 profile。逐个 PSI 根要求 `shouldInspect` 且未限定为 essential。声明配对检查的注解器需要查到对应显示键并在当前文件启用。未找到时报告插件问题并排除该项。
* 各根存入 `HashMap`。按其条目和根内列表迭代，检查取消及 `DumbService.isUsableInCurrentContext`。主检查没有 editor，因此调用单参数 `collectInformation(root)`。已读取的文件错误标志只用于另一个重载。索引未就绪时跳过当前采集，其他异常交 `processError`，其中 `Logger.shouldRethrow` 指定的异常继续抛出。只保存非空输入。
* Java 注册的 `JavadocHtmlLintAnnotator` 配对 `JavadocHtmlLint`，在 `Inspections.xml` 中默认关闭，级别 ERROR。即使启用，仍需要有效的 `PsiJavaFile`、至少 Java 8、虚拟文件属于源内容，且文本包含文档注释起始串。它在读操作取文本，按文件字符集复制，按模块、项目、内部 JDK 顺序选择运行环境，外部命令成功才从标准输出解析诊断。仅匹配 Java 语言不足以触发。
* 空语言注册的 `EslintExternalAnnotator` 也会参与候选。`JSLinterWithInspectionExternalAnnotator.collectInformation` 先查项目可信、即时检查的启用状态、无上下文、可接受的文件及本地文件系统，再查多根文件限制、配置状态和非空文档。`EslintUtil.getFileKind` 可通过额外扩展名配置提前命中，常规路径要求项目内容与文件 glob 同时匹配。不能仅凭通用注册推断一定启动外部服务。
* `ExternalAnnotatorManager` 使用合并队列，构造延时 300 毫秒，Update 以文件为身份。排队前记修改戳。执行前检查项目和修改戳，用文档变化监听器包住 `doAnnotate`，进入读操作再次检查取消和修改戳才 `doApply`、`doFinish`。后者展平 annotation holder，用 `HighlightInfo.fromAnnotation` 转换，在高亮 session 中发布结果。被拒绝的任务若项目仍存活，在不可取消读操作执行 finish。两条路径均在 finally 设置完成标记。
* `ExternalToolPass.getInfos` 偏移 3 至 17 计算当前墙钟加 60 秒。未完成时 24 检查取消，28 休眠 1 毫秒，31 让出线程，34 至 42 比较截止时刻。超出即退出并返回当时字段值。这里没有把超限转换成 MCP 的 `timedOut`，也没有承诺固定等待 60 秒。外层预算和取消见[入口文档](lint-entry.md)。

## Rust 对应点和待追依赖

基于 `76d1a4b`。`crates/engine/src/tools/code/inspection.rs` 的 `file`、`batch` 设定最低级别并消费检查器输出。`crates/inspect/src/lib.rs` 的 `Analyzer::check` 在 Java 分支串接 `source`、`duplicates`、`platform`，随后对整份结果先区分错误，再按归属范围、行列、级别等排序，并以 subject、描述、行、列对相邻项去重。该逻辑也作用于兼容模式。上面两处 IDEA 合并点都没有这套全局操作。每个生产者内部的筛选、合并和顺序仍须单独追，不能据此直接删去 Rust 去重或添加随机排序。

后续依赖包括普通访问器、注解器和错误元素的分派，局部检查引擎、profile 和抑制，注入片段到宿主的映射，以及外部诊断到 `HighlightInfo` 的转换。此文不以静态注册断言某插件在特定进程里已加载。
