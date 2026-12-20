# 共享语义复核

按[执行方案](../IDEA_ALIGNMENT.md)追踪各个入口。IDEA 构建、REA 和六个工程见[固定输入](round10-six.md)。下表记录目标构建中确认的依赖。每行只覆盖所列分支，未证明其余行为相同。

## 入口和依赖

| 使用者 | IDEA 的执行链及关键输入 | Rivo 对应位置 | 未闭合的边界 |
|---|---|---|---|
| get_file_problems、lint_files | AnalysisToolset 的两个入口调用 collectLintFiles，按文件与最低严重度创建 LintFilesCollectorRequest，再进入 LintFilesAnalysisSupportKt。单文件入口从首项提取错误和超时，批处理保留工具 ID | [file、batch](../../crates/engine/src/tools/code/inspection.rs) → [Analyzer](../../crates/inspect/src/lib.rs) → [Java 来源和遍历](../../crates/inspect/src/source.rs) | 上游调度顺序、部分检查、跨文件和 SDK 事实。批处理独立验证未分析项和超时 |
| get_symbol_info | CodeInsightToolset 用文档行起始位置加列偏移，校验文档范围。PsiFile.findReferenceAt、resolve 和 DocumentationTarget 指针分别参与定义位置和文档。文档 HTML 经 HtmlToMarkdownConverterKt 转换 | [info](../../crates/engine/src/tools/code/navigation.rs) → [源码与库](../../crates/classpath/src/documentation.rs) → [Java 文档](../../crates/java/src/navigation/java_doc/mod.rs) | 测试依赖、相对链接、注入代码解析、空白。先前的推断见[声明契约](round10-inference.md) |
| analyze_calls | AnalysisToolset → CallHierarchyAnalysisSupportKt.analyzeCalls 校验查询、深度、子项偏移、预算 → CallHierarchyAnalyzer.analyze 选择入口、方向、引用、节点、分页和渲染 | [calls](../../crates/engine/src/tools/code/navigation.rs) → [调用解析](../../crates/classpath/src/calls)与源码解析器 | [调用复核](round10-calls.md)中 JShell 合成节点的身份和进程计数、来源选择 |
| 四项共用 | 模块源码根、依赖顺序、SDK、声明身份、可见性、方法适用性、重载和契约 | [工程](../../crates/project/src)、[类路径](../../crates/classpath/src)、[语法](../../crates/syntax/src)、[Java 解析](../../crates/java/src/resolve) | 需要核对每个使用者实际采用的范围和事实来源。整库检索可命中的类未必对当前文件可见 |

## 检查结果的来源

目标构建的 intellij.mcpserver.toolsets.jar 由 REA 提取，归档校验值前缀为 1c6966fad65d。Fernflower 未能完整还原 LintFilesAnalysisSupportKt 的协程，用同一份 class 的 javap -c -p 复核。runLintMainPassesAttempt 进入 DaemonCodeAnalyzerImpl.runMainPasses。createLintFileResult 的指令顺序为 asSequence、filter、map、toList。createLintProblem 从 HighlightInfo 取 startOffset、severity、inspectionToolId 和 description，行列由 Document 决定。Daemon 按 pass 汇入 getInfos()。MCP 层没有再排序。仍需按实际 pass 和访问器核对来源与同位置多条问题，不能以最终响应的字面顺序反推出通用排序键。

## 起点验证

沿用 5a6320a 的[六项目原始对照](round10-six.md)。阶段开始时在工作区重跑了 Sample 方法契约与索引快照的两项失败用例。原 Sample.java 另查一次重载，5 个 IDEA 响应完整相同。快照按项目数据逐字节检查，并与普通视图独立对照。另存了尚未验收的 SDK 搜索优化以隔离行为对照。工具清单测试在空表时失败，补齐 89 项后与原有两项协议测试一并通过。
