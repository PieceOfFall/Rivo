# 返回值与赋值右侧的可空性

在 Linux 版 IntelliJ IDEA Ultimate 2026.3.1（IU-263.8311.190，Temurin 21）完成索引后，MyBatis 3 的固定抽样第 136 个 `get_symbol_info` 请求指向 [DefaultResultSetHandler.java 第 493 行](https://github.com/mybatis/mybatis-3/blob/f4813a516088d2ae3e6f2bd4ed9f699f1c16db51/src/main/java/org/apache/ibatis/executor/resultset/DefaultResultSetHandler.java#L493-L523)。IDEA 返回完整文档，仅 resultMap 形参标为非空。第九轮和 91bd1a8 发布版在这里发生栈溢出，整个 stdio 进程退出。

[独立输入](../../tests/fixtures/navigation/returns/Flow.java) 使用 Java 17 语言级别。仅对 choose 方法查询一次即可复现。旧实现只比较赋值起点与读取位置，右侧读取也看到了正在计算的赋值。遇到含自身引用的条件表达式会反复求同一个右侧。即使避免这一次重入，合并所有早期赋值也会在覆盖写入、不同作用域和提前退出时引入错误结果。

## IDEA 的处理过程

REA 导出并用同一安装的 Fernflower 复核 `intellij.java.analysis.impl.jar`（SHA-256 前缀 fd11dec28f82）中的 MethodReturnInferenceVisitor、MethodReturnInferenceResult、InferenceVisitor、MethodData。以下源码位置使用同一构建的 JetBrains 提交。

- [表达式和局部绑定](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/dataFlow/inference/MethodReturnInferenceVisitor.java#L109-L145)。先解开括号与类型转换，通过 FileLocalResolver 取得局部变量或形参声明，条件表达式合并两个分支。
- [语句入口](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/dataFlow/inference/MethodReturnInferenceVisitor.java#L210-L293)。先检查条件表达式的非空保护，再从包含当前读取的语句之前向前查找。带参数方法中的局部变量读会把直接的可空证据降为未知。该规则不影响整个表达式直接返回 null。
- [最后一次写入和分支](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/dataFlow/inference/MethodReturnInferenceVisitor.java#L295-L408)。声明和块从后向前检查。普通赋值求右侧，复合赋值产生非空值。处理 if 时先区分不能继续执行的分支。语句没有给出证据时可以继续往前，写入后值未知时应停止。
- [读写与短路](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/dataFlow/inference/MethodReturnInferenceVisitor.java#L410-L487)。区分写入与必经的解引用。短路运算的后续操作数不能用来证明非空。lambda 与匿名类有独立的执行上下文。

IDEA 在同一进程内完成了 [18 个方法的连续查询](../../tests/stdio/return_inference.rs)。例如 choose 和 nested 的返回值无注解，unchanged、finalWrite 为非空，dropped 为可空。overwritten 的形参有非空注解，返回值没有。回归通过公开 MCP 检查每次返回和后续请求，进程提前退出即失败。
