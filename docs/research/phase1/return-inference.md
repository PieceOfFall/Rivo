# 源码方法的返回值推断

IU-263.8311.190。`InferenceVisitor.calcData` 在[轻树](source-inference-index.md)上用 `MethodReturnInferenceVisitor` 扫语句，记录值的可能空性、委托方法名和调用范围。[源码推断](source-inference.md)稍后用 PSI 还原目标。此处为专门的返回值访问器。

## 直接表达式与合并

`visitNode` 遇错误节点、没有值的 return 记 hasErrors。有表达式就与累计值合并。遇方法调用，引用名为 exit、限定引用名为 System 且其下无其他表达式时记 hasSystemExit，不查全名解析。初始 TOP 为空枚举集，无方法名和范围。

* `getExpressionValue` 用 `JavaLightTreeUtil.skipParenthesesCastsDown` 剥括号和非基本强转。当 TYPE 唯一子项为 IKeywordElementType 时视为基本强转并停止。缺表达式给 UNKNOWN。null 字面量给 NULLABLE，其他字面量、lambda、new、方法引用、二元和多元表达式给 NOT_NULL。
* 方法调用可从首子节点取得名字时，159 记录该名和相对方法体的表达式范围，此刻空性集合为空。三元表达式恰有三个操作数时 238 合并后两项。引用经 272 [FileLocalResolver](purity-inference.md) 得到局部量或参数才在 310 跟踪变量。其他未知。
* 180 进入 switch 表达式。缺块给 UNKNOWN。存在箭头规则时逐个判 `PsiSwitchLabeledRuleStatementImpl.BODY_STATEMENTS`，表达式语句取值，throw 不贡献，块收集 yield，缺主体或无可用值给 UNKNOWN。无箭头规则直接从块收集 yield。访问器只沿 Java 语句和 CODE_BLOCK 下钻，遇 yield 取首个表达式。所有可用值按次序合并，最终为空也给 UNKNOWN。
* `ReturnValue.merge` 先并空性枚举集。仅一边有委托则保留其名和范围。两边都有时 83 比较名字，相同在 102 按左、右拼接范围，即便重载目标不同也尚未解析。不同则用空字符串、清空范围并在 122 加 UNKNOWN。

## 从变量逆向找值

`findVariableValue` 从引用沿表达式向外。落在三元真分支且条件证明非空，或落在假分支且反条件证明非空，直接给 NOT_NULL。遇语句才调用 `findValueBeforeStatement`。201 只要当前方法有任一参数，就把从这条回溯取得的 NULLABLE 替成 UNKNOWN，保留已有其他标记和委托信息。方法参数列表取所有 PARAMETER 节点。走到别的节点或无父节点给 UNKNOWN。

1. 块内从前一项倒查，第一份非 null 结果结束，UNKNOWN 也会结束。只有外面还是块语句才继续上溯。位于 while 中只认正向非空条件。synchronized 先分析锁，没证据再追前文。位于 if 的第一或第二分支时分别用正向或反向条件判非空，未判定则先看条件表达式的作用，再查 if 之前。
2. `findValueInStatement` 对表达式语句看表达式。声明语句逆序查局部变量，找到目标用其初始化值，其他声明检查初始化中的赋值和解引用。块逆序找首个非空结果。if 先单独处理。剩余语句若内部赋值给 UNKNOWN，否则无证据。
3. `findValueInIfStatement` 分别计算两边是否突然结束以及各自变量值。break、continue、return、throw 和末条属于这类的块算结束。仅一侧结束且条件能确认另一侧非空时，补上另一侧缺值。将结束侧的值替换为继续执行侧的值。仍缺的分别从判空条件或条件表达式取值，只有两边都有证据才合并。
4. `findValueInExpression` 直接给目标赋值时，普通赋值用右边，其他赋值给 NOT_NULL。否则嵌套写入给 UNKNOWN，必经的解引用给 NOT_NULL，都没有则返回 null 让调用者继续找。

`isReferenceToLocal` 此后按无表达式限定、父节点不是方法调用且标识符相同判定。`isAssignedInside` 广度遍历，引用是赋值的首表达式或在前后缀操作下就认写，无 ++、-- 的再次筛选。跳过 lambda、类型参数列表和匿名类。`isDereferencedInside` 以直接父节点是引用或数组访问为证据，也跳过上述三种子树。条件、switch 及短路二元或多元只展开首表达式。

`isNullCheck` 剥外层括号和非基本强转，有写入先拒绝。正向接受左侧为该变量、右侧直接是 null 字面量的 !=，反向用 ==。正向与和反向或只要任一操作数满足即可。前缀 ! 翻转方向，instanceof 只接受正向。没有把 null 左右交换的分支。

## 如何交给 PSI

`getResult` 先看 NULLABLE。伴随 System.exit 在 83 给固定 UNKNOWN。没有直接非空、错误或未知标记且有委托时 128 给带 NULLABLE 的 FromDelegate，否则 114 给固定 NULLABLE。没有 NULLABLE 时错误或未知导致无结果。有委托在 168 创建 FromDelegate，初值取决于有无直接非空，分别为 NOT_NULL 和 UNKNOWN。没有委托只有直接非空才在 183 给固定 NOT_NULL。

* 固定值直接返回空性，可修改性未知。`FromDelegate.getNullability` 对初值 NULLABLE 直接返回可空。否则要求所有委托满足 `isNotNullCall` 才返回非空，失败给未知。按窗口恢复 PsiMethodCallExpression，缺失抛恢复异常。86 基本调用类型直接通过。101 解析后若目标在当前源码推断栈或就是调用方法也通过，其他要求存在目标且 157 通过 `NullableNotNullManager.isNotNull`。
* `FromDelegate.getMutability` 对初值 NOT_NULL 给 UNKNOWN。其他逐项恢复并解析，目标缺失、自身或递归栈中都给 UNKNOWN，目标返回类型为不可变类型时给 UNMODIFIABLE，否则取目标的 Mutability。58 逐个 join，空序列给 UNKNOWN。相同值保留，不同且有 UNKNOWN 或 MUTABLE 给 UNKNOWN，剩下按 MUST_NOT_MODIFY、UNMODIFIABLE_VIEW、UNMODIFIABLE 顺序选择。

Rivo 对照 `crates/java/src/navigation/java_doc/expressions/returns.rs` 的 `infer_return_facts`、`evaluate`、`expression`、`previous`、`join_if`、`effects`、`null_check`。`expression` 分派未列 switch_expression，当前会走未知分支。`effects` 对数组访问取 array 字段，IDEA 此处只看直接父节点种类。Rust 在比较右边判 null 前再次去括号和强转，IDEA 这层检查直接字面量。Rust 取得委托时就调用 `call_info`，IDEA 到合并后才恢复调用。以上为静态差异，未测其对公开结果的实际影响。
