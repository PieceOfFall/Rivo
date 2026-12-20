# 怎样判断异常已经处理

IU-263.8311.190。`com.intellij.codeInsight.ExceptionUtil`、`PsiCatchSectionImpl`、`UnhandledExceptions` 以及 intellij.lombok.jar 中的 `SneakyThrowsExceptionHandler`。关联[受检异常推断](inference-exceptions.md)与检查器对 throw、try 和 throws 的使用。下列偏移为方法内字节位置。

## getHandlePlace 从当前节点逐层向上

`HandlePlace` 有 UNHANDLED、UNKNOWN 和记录 try、catch 参数的 TryCatch。`fromBoolean(true)` 给 UNKNOWN，`isHandled` 只看是否不等于 UNHANDLED。当前节点或直接父为空或等于 topElement 就给 UNHANDLED。每层先在 100 问自定义扩展，任一同意即 UNKNOWN。

| 父节点 | 处理 |
|---|---|
| 方法 | 138 查 throws，任一代入后可从该异常赋值即处理。普通方法替换为空 |
| 类 | 普通类直接未处理，匿名类在 184 继续向外 |
| lambda，或方法引用且当前是引用名节点 | 229 取目标函数式接口方法的 throws，使用接口替换。找不到接口类型或接口方法时 `isDeclaredBySAMMethod` 保守返回 true |
| 类初始化器 | static 未处理。非匿名类的实例初始化器在 306 要求构造器非空且每个都声明可接收的异常。匿名类实例初始化器可继续向上 |
| try 语句 | 当前为 try 块或资源表，349、388 问 getCaughtPlace。若存在不能正常结束的 finally，先给 UNKNOWN。否则按顺序取首个可接收的 catch 参数返回 TryCatch。当前为 catch 节时只看 436 的 finally 是否突然完成，不能由同一 try 的兄弟 catch 接住 |
| Java 代码片段或文件 | 片段调用自己的 ExceptionHandler，有且接受才算处理。服务端页面文件 UNKNOWN，普通文件 UNHANDLED |
| 字段初始化表达式 | 非 static、所属类非空且非匿名，624 走所有构造器判定。其他继续向外 |

未命中终止条件时 643 递归父层。`blockCompletesAbruptly` 用 LocalsOrMyInstanceFieldsControlFlowPolicy、false 求流，35 取全区间的完成原因，没有位 1 即成立。AnalysisCanceledException 在这里 56 也按突然完成处理。

## 自定义扩展

同版 intellij.lombok.xml 在 `com.intellij.custom.exception.handler` 注册 `SneakyThrowsExceptionHandler`。注册不证明每个工程里都启用。`isHandled` 在 10 先检查祖先。最近 lambda 或有可接收 catch 的 try 会让此扩展**返回 false**，由普通规则处理。遇未接住的 try 继续查，遇方法或没有祖先才结束这项检查。topElement 为代码块也不接管。

28 取外层方法，44 查看构造器 this 或 super 调用。若该调用 getThrownExceptions 与当前异常的单元素集合有交集，不接管。55 才按 `lombok.SneakyThrows` 查注解。value 的缺省为 Throwable，空表或首个 Throwable 接受。其余先看任一 Throwable 或类型相等，再解析异常类与每个声明类类型或析取的类分量做 isInheritorOrSelf。没有找到该注解不接管。

## 精确重抛

`getPreciseThrowTypes` 去括号后，若引用解析为 catch 参数则取该 catch 节的 getPreciseCatchTypes。普通表达式类型非空交单项，空则无项。

* 无参数给空，其他在 catch 节上缓存，依赖项目 PSI。启用 MULTI_CATCH 且 30 检查 effectively final 时，遍历 catch 块引用，解析与该参数对象同一并被写则立即停止、拒绝精化。不能精化时用声明类型单项。
* 42 取 try 块和资源表各自 getThrownExceptions。88 排除可由当前节之前的任一 catch 接收者。没有剩余则空。声明为析取类型时对每个分支单独计算后拼接，不自行去重。
* 38 若某个抛出类型可以接收当前声明分量，则加声明分量。否则当声明能接收抛出类型，或声明正是 Throwable、Exception、Error 之一且抛出为 unchecked 类类型，加入抛出类型。

## 三种遍历不能混用

1. `ExceptionUtil.getUnhandledExceptions(PsiElement[])` 先问当前节点未处理异常，按可赋值关系合并。lambda、方法引用仅为数组中的根时才下降。此为[推断约束](inference-exceptions.md)直接调用的版本。
2. `getThrownExceptions` 的 `ExceptionUtil$1Visitor` 跳过普通类和 lambda。匿名类只下降参数列表。调用以 advancedResolve(false)、new 以 resolveMethodGenerics 取方法。将 throws 替换后按外层位置校正，捕获取上界。throw 收精确列表中的类类型，资源表先收 close 再遍历。try 在 visitTryStatement 转交 getTryExceptions 后结束该层。该方法先并入资源关闭异常及 try 块，158、167 去掉能被 catch 接收者，再并入各 catch 块。274 求 finally 的控制流完成原因，289 没有位 1 时仅保留 finally 的异常，否则合入。此处 AnalysisCanceledException 被捕获后保留原列表，与 getHandlePlace 的异常处理不同。
3. `UnhandledExceptions.collect` 返回集合和 hasUnresolvedCalls。方法引用只向限定表达式递归，lambda 直接 EMPTY。调用在 38 收未处理异常，若没在重载检查且 50 的 resolveMethodGenerics 是 EMPTY，排除数组创建以及空实参且类引用可解析的 new 后置未知标志。普通子节点按顺序递归，在 668 做集合并集和未知位的或。空集合仍能表示 UNKNOWN。
4. 上述 collect 遇构造器体且 227 没有显式 this/super 时，还查首个非 private 无参父构造器的受检异常，并枚举本类非 static 初始化器。各自先以初始化器为边界，再在构造器体 553 复查是否仍未处理，保留未知位。`ofMethod` 以方法作 top、过滤同一方法自调用。构造器另合并各非 static 字段初值，允许自调用。`fromTryStatement` 只合并 try 块与资源表。

`76d1a4b` 的 `crates/inspect/src/exceptions/mod.rs` 在方法层按是否 annotated("SneakyThrows") 决定调用 finish，另有 handlers、initialization、sites 和 `crates/java/src/resolve/exceptions`。仅按注解存在跳过 finish 不能表达上面按当前异常、祖先、构造器调用与边界决定的扩展返回。仍须沿控制流实现确认正常完成与取消的产生条件。
