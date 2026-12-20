# JavaPrintToLogpoint 从解析到登记

IU-263.8311.190。REA 清单内 `intellij.debugger.logpoints.java.jar`、`intellij.debugger.logpoints.backend.jar`、Java 调试器及平台调试器类，按 Fernflower 和 javap 方法内偏移复核。适用于两个文件检查入口的[局部检查](local-execution.md)。没有执行调试或修复操作。

## 入口与被报告的元素

* `intellij.debugger.logpoints.java.xml` 的 JAVA 局部检查默认打开，短名 JavaPrintToLogpoint，级别 DEBUGGER_SUGGESTION。JavaPrintToLogpointInspection.getDefaultLevel 取调试器建议级别。文件须是 PsiJavaFile 并排除 PsiCodeFragment。[方案和文件筛选](local-gates.md)另行生效。
* buildVisitor 在 10 建 JavaNextExecutableLineHooksProvider，37 以 holder 的项目和文件定一次高亮类型，51 传给 JavaElementVisitor。`buildVisitor$1.visitMethodCallExpression` 在 12 排除零个实参。没有恰好一个实参的前置要求。27 先走 isSystemOutPrintln，失败才在 43 走 isJavaLangIoPrintln。两者都从 methodExpression 取引用名，须等于 println。
* 第一条在 30 要求限定表达式自身是 PsiReferenceExpression，63 解析成 PsiField，98、114 所属类全名等于 `java.lang.System`，131 字段名等于 out。147 对调用本身 resolveMethod，163、172 要求方法所属类全名等于 `java.io.PrintStream`。这里没有再读字段 static，也没有要求源码出现 System 字样。固定类型不是通过继承关系判定。参见[引用解析](reference-resolution.md)、[候选](method-candidates.md)和[重载](overload-order.md)。
* 第二条 30 直接 resolveMethod，46 查 static 修饰，所属类全名须等于 `java.lang.IO`，对限定词无额外要求。任一解析缺失都会使相应路径失败。66 取引用的 name element，空则不报。92 从 `messages/JavaLogpointsInspectionBundle.properties` 取 `inspection.print.to.logpoint.problem.descriptor` 或 `inspection.print.to.logpoint.io.problem.descriptor`。英文默认分别以 `'System.out.println()'` 和 `'IO.println()'` 开头，后面都是 ` call can be replaced with a logpoint`。99 将**名称元素**作为 printCall 交给 NextExecutableLineLookupKt，后面的语句查找、起始行、登记位置均由此出发。

## 项目状态及两次检查

1. PrintToLogpointModuleInspectionStateKt.getPrintToLogpointProblemHighlightType 用 ModuleUtilCore.findModuleForPsiElement 取模块名。名称非 null 且项目服务的 disabledModuleNames 包含该名时为 INFORMATION，其余 GENERIC_ERROR_OR_WARNING。服务缺失走 serviceNotFoundError。持久化组件写 `$PROJECT_FILE$`，SettingsState 用 stringSet，增删发生变化才递增变更计数。`intellij.debugger.logpoints.backend.xml` 的 PrintToLogpointModuleListener 在移除时删旧名，批量重命名时将变化的旧名一次映到新名，重建 LinkedHashSet 并去重。集合变化才替换并请求 daemon 重启，移除也只在确实删除时重启。
2. `analyzeAndRegister` 在 37 查 `xdebugger.logpoints.enabled`，读取的兜底是 false，`intellij.debugger.logpoints.shared.xml` 注册的默认值是 true。未开启直接退出。类型为 INFORMATION 时 53 还要求 holder.isOnTheFly。这里的[主检查路径](local-execution.md)传 true，因此要一直追到[高亮映射](local-highlight.md)与[最终严重度门槛](lint-entry.md)。INFORMATION 的 10 低于 MCP 三种门槛。
3. 62 取包含语句。88 的 noLogpointsOnElementLines 要非空且非零长的语句范围、containingFile、其 originalFile 的 virtualFile 及 PSI 文件对应的 Document。83、98 用 start 与 end 减一定位首末行。196 对含两端的各行按序执行下述判断，首次失败即退出。
4. 107 的 computeNextExecutableLine 只接受 [lookup 的 Found](logpoint-anchors.md)。用名称元素重取文件、原虚拟文件和文档，任一缺失即空。131 定位锚点起始行，149 再做一次相同判断，失败不回头换候选。168 用 SmartPointerManager.createPointer 保存锚点，178 封装 NextExecutableLine。
5. 129 用名称元素所属模块再取一次状态，模块或名称缺失时切换修复为空，否则以当前是否禁用的反值建 TogglePrintToLogpointInspectionIntention。155 构造 PrintToLogpointQuickFix，167 按打印替换、模块切换顺序剔除空修复。183 在名称元素上 registerProblem，传原消息和高亮类型。替换时的表达式合法性限制不能提前并入此分支。

## 何时认为这行可用

* CreateLogpointKt.noLogpointsOnLine 先取项目的 XBreakpointManager。XDebuggerUtilImpl.getLineBreakpointTypes 由 XBreakpointUtil.breakpointTypes 读取 XBreakpointType.EXTENSION_POINT_NAME，保留 XLineBreakpointType。`java-debugger.xml` 注册 JavaLineBreakpointType，Java 钩子允许列表仅这个 Class。108 用运行时精确 Class 成员关系判断，121 调[行断点可放置判断](logpoint-anchors.md)，先收集通过的类型。
* 在收集到的类型里**存在**至少一种没有占位才成功。无可用类型返回 false。238 按类型查询 `INTER_LINE`，只保留 XLineBreakpointImpl，332 结果为空即 true。XBreakpointManagerImpl.doFindBreakpointsAtLine 在 43 用可取消锁读该类型的断点集合，只保留 XLineBreakpoint，要求文件 URL、行号、placement 均相同。这里没有读 enabled、日志表达式或挂起策略。XLineBreakpointImpl 在状态锁下取行与位置，LineBreakpointState 的默认和 null 回退均为 ON_LINE，普通行内断点不会单凭同一行被算作占位。

## 静态对照

`crates/inspect/src/source.rs` 先检查启用和文本包含 print，`console.rs` 的 stream 要求接收者有 field 子节点，用 api_field 判定静态 System.out 或 err，console 仅为 out 的 println 给日志断点建议，要求正好一个实参。未见第二条 IO 路径、同样的目标方法归属检查、模块名集合、注册开关及行间占位查询。数组转换建议共用部分前置筛选，但报告元素不同。仍要区分项目实际启用的插件、设置和调试器保存的行状态，未做运行对照。
