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

## 原生复测

Linux x86_64 下通过同一 stdio 客户端发送第一个方法的查询，修复前服务端报栈溢出，客户端收到 Unexpected EOF。修正后在同一进程中验证完 18 个返回值及形参的注解。新增的压力测试使同一变量先后经过 2,048 次两侧均读取旧值的条件赋值，末尾仍可推断为非空。按声明和语句入口复用已求得的值，用显式工作栈处理这一依赖链。源码引用解析与返回值推断共享局部声明的作用域判断。

- `cargo test --locked -p rivo --test stdio return_inference` 通过 2 项，`cargo test --locked -p rivo-engine --test analysis documentation::` 通过 57 项。Java crate 的全目标 Clippy 通过。
- 第 136、137、138 个请求连续成功。三份原始 Markdown 仅有形参缩进差异，首轮均计为不匹配。MyBatis 的全部 210 个请求随后在同一进程跑完。文件诊断 94/120、符号 42/60、调用树 30/30 完全一致，其中包含一项两端一致的错误。
- 单独核对 18 项独立样例的完整文档时，目前只有 1 项完全相同，17 项还存在纯度或变更目标注解差异。这批原始返回值作为下一步复测依据。

## 单次调用与变更目标

从 IU-263.8311.190 的同一归档额外导出 PurityInferenceVisitor、PurityInferenceResult、JavaSourceInference、MutationSignature、JavaMethodContractUtil、HardcodedContracts、SpecialField、ProjectBytecodeAnalysis、HardCodedPurity、PurityAnalysis 和 PuritySolver。用 REA 导出的内部类与反编译代码逐步对照调用点。

- [PurityInferenceVisitor](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/dataFlow/inference/PurityInferenceVisitor.java#L47-L126) 在轻量树阶段收集写入目标和至多一个调用，包含带实参表的对象构造。数组创建不计调用。直接写入当前对象的非静态成员先按字段表归类，其他引用之后按符号判定。读取 volatile 字段另经 FileLocalResolver。锁语句本身不使推断失败。
- [inferenceResults.kt](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/dataFlow/inference/inferenceResults.kt#L54-L116) 接受局部变量和形参的重赋值。数组元素写入只接受声明和所有赋值均为新建数组的局部引用。递归调用有单独的保护。被调用方法仅修改接收者时，只有无显式限定或限定为当前对象才能把这个变更转给外层方法。
- [MutationSignature.fromCall](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/dataFlow/MutationSignature.java#L288-L332) 先解析调用目标，查询特殊字段、方法契约或构造器。注解输出通过 DefaultInferredAnnotationProvider.createContractAnnotation 合并 value、pure 和 mutates。不能给未知调用默认添加 pure。
- [委托返回值](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/dataFlow/inference/inferenceResults.kt#L129-L167) 检查各委托调用的目标。MyBatis 第 170 项的接收者来自 Class.getDeclaredConstructor，调用目标是 Constructor.newInstance(Object...)。仓库[同版 JDK 注解元数据](../../crates/java-se/data/annotations/README.md)已经记录该声明返回非空。原推断按字符串猜测一部分调用，未查询此声明。

[Purity.java](../../tests/fixtures/navigation/returns/Purity.java) 和 [Mutation.java](../../tests/fixtures/navigation/returns/Mutation.java) 另录了 23 和 24 个方法。包含两个相同参数个数的重载、重名的 Math、别名数组、字段遮蔽、对当前对象及其他对象的调用。实录中 Mutation.local 的形参与成员同名，期望仍是 mutates = "this"。Mutation.readThis 的带限定读取和 Purity.testReadVolatile 的不带限定读取也有区别。公开接口的三组契约断言在 461ad59 均失败，原两项回归继续通过。

[Delegates.java](../../tests/fixtures/navigation/returns/Delegates.java) 在同一份 Java 17 工程里补充 10 个反射和重载用例。前 3 项的返回值有非空标记，用户声明的同名接口方法没有。Objects.requireNonNull 的 String 和 Supplier 重载产生相同的条件契约，Supplier 版本没有 pure。最初仅按类型比较已推断的实参，把 lambda 当成未知类型，无法排除接受 String 的候选。REA 导出 intellij.java.psi.jar（7c83ea6712c7）的 MethodCandidateInfo 与 LambdaUtil，以及 intellij.java.psi.impl.jar（894950f4c796）的 PsiLambdaExpressionImpl 与 JavaMethodsConflictResolver。前者检查每个表达式对候选形参的潜在兼容性，后者在 isPotentiallyCompatible 中先检查是否为函数式接口和形参数量，再检查方法体与返回值。原有源码重载路径已经有前两项判断，Java SE 声明选择缺少调用点的表达式信息。未解析接口不能据此判为不兼容。

### SDK 字节码中的副作用

反编译同一构建的 DataInterpreter、EffectQuantum、DataValue、BytecodeAnalysisConverter 后，核对 Temurin 21 的 java.lang.Throwable、java.lang.Object 与 java.lang.Math 的 Code 属性。DataInterpreter 把写入的接收者、目标字段和调用时的参数分开记录。读 volatile 字段不能当作透明读取。HardCodedPurity 把 Throwable.fillInStackTrace() 记为修改接收者。BytecodeAnalysisConverter.addEffectAnnotations 只在转换构造器的签名时忽略对新实例的写入。Throwable 的构造器同时含有对自身的 putfield、读取静态哨兵和调用 fillInStackTrace，不能从构造器名称推断纯度。Java 17 语言级别的公开接口对照中，修正重载选择后 4 组通过，3 组仍失败。涉及构造器及 Math.abs 的 9 个方法仍缺少纯度或变更目标。

### 分支中的委托方法名

一轮独立回归出现 [buildStream](../../crates/engine/tests/analysis/documentation.rs) 的互补条件合并失效。保留原断言，再以 [Branches.java](../../tests/fixtures/navigation/returns/Branches.java) 在相同 IDEA 环境录制 11 项。两路分别调用 trim 时推断非空。trim 与 strip 或 empty 与 of 分属不同名称时，返回值没有非空注解，但各分支可以产生非空契约。该区别同样适用于不同的 return 语句及赋值分支。返回 this 和类字面量均无自动非空注解。

[ReturnValue.merge](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/dataFlow/inference/MethodReturnInferenceVisitor.java#L516-L569) 保留委托方法名和表达式范围，不同方法名相遇时引入未知。契约由分开的 MethodCallContract 判断委托目标的空性。二者在 JavaSourceInference.postProcessContracts 处汇合，已推断返回非空时才去掉冗余的非空契约。

### 复测记录

对照文档时只比较原始 MCP 结果，不归一化空白或推断注解。新实现对 18 个 Flow、24 个 Mutation、10 个 Delegates、11 个 Branches 共 63 个请求逐个一致。8 项 stdio 回归及原有的 57 项引擎文档测试全部通过。Java 与 classpath 两个 crate 通过全目标 Clippy。保留之前的 buildStream 断言。6 个真实项目的 293 项符号查询从 245 项完全一致提升至 255 项，新增 Guava 5、Commons Lang 4、MyBatis 1，未丢失已有匹配。

当前限制包括源码委托深度保护、Java SE 外部注解的覆盖面及字节码证明范围。后者使用项目所选 SDK 的实际二进制，按声明参数类型及构造器描述符查询。每次证明有 24 个类、4 MiB 和 4,096 条指令的上限。未识别的副作用、复杂控制流中的接收者身份、无 Code 属性和缺少目标时不证明纯度。完整的静态效果方程求解和所有第三方库方法尚未覆盖。
