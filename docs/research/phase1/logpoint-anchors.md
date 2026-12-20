# 日志断点的候选和可放置行

IU-263.8311.190，同版 REA 类清单、Fernflower 与 javap。上游为 [JavaPrintToLogpoint](logpoint-inspection.md)。这里要分开两个问题。候选算法按语句寻找元素。调试器按文档行重新遍历 PSI，决定该行能否放置断点。

## NextExecutableLineLookup.lookup

1. 14 重新调用 JavaNextExecutableLineHooksProvider.getContainingStatement。PsiTreeUtil.getParentOfType 从名称元素含自身向上找到首个 PsiExpressionStatement。父为 PsiCodeBlock 直接接受，父为 if 需与 then 或 else 分支对象相同，父为循环需恰为循环体，父为标签需恰为其语句，其他拒绝。不再向上重试外层语句。钩子另有 shouldBeReplacedWithLogpoint 比较整条表达式和输入元素的范围，在本次登记调用链中未见调用。
2. 34 检查直接父为 PsiCodeBlock 且 getStatements 的 singleOrNull 与当前语句同一，命中直接 NotFound。非代码块父不触发该规则。文件或文档缺失同样失败。108 以输入名称元素开始行初始化最低行号。
3. 从语句的 nextSibling 开始逐个处理。132、143、154 跳过 PsiWhiteSpace、PsiComment 和语句分隔符，Java 沿用接口的分隔符默认 false。177 直接兄弟是循环或标签时立即 NotFound，不走块尾兜底。其余在 204 读取兄弟开始行，用当前行号与它的最大值更新最低行。227 调 Java 覆写的 findAnchorElement。该方法重取文件和文档，失败为 null，继续下一个兄弟。首个非空锚点立即 Found，允许同一行。
4. 所有兄弟耗尽时 266 调 getInnermostEnclosingBlockRBrace。只有语句的直接父为代码块，且该块的直接父为 PsiMethod 或 PsiSynchronizedStatement，才在 77 取右花括号。缺失则 NotFound。兜底直接返回锚点，仍受上游对目标行的断点检查。

## Java 钩子的判断

findFirstReachableAnchor 对 null 或循环给空。57 为 if 路径，以 JavaPsiFacade 的[常量求值](constant-evaluation.md)取条件，布尔真、假分别只递归 then、else，缺分支返回空。其他值只检查 if 自身首行。65、108 对代码块顺序递归语句，首个非空即返回。在这个递归中遇循环只让该项为空。141、151 展开块语句，160、170 展开嵌套标签。其他 178 走 startsWithExecutableLine，要求元素有范围，开始行不低于传入行号，且**该元素首行**有可执行代码。此覆写没有使用接口默认的 canPutAt 分支。

DocumentUtil.getLineTextRange 取行起止偏移。hasExecutableCodeOnLineRange 对空元素、空范围引用或不相交返回 false。TextRange.intersects 为最大起点小于等于最小终点，边界相接也算。以下按 JVM 类型分派顺序列出，递归沿用同一行范围，或条件均短路。

| 分派 | 命中条件 |
|---|---|
| 0 代码块、1 块语句 | 直接语句任一递归成功，或递归其代码块 |
| 2 声明语句 | 声明元素中有 PsiVariable 且存在初始化式。没有再限定初始化式本身和该行相交 |
| 3 try、4 catch | 资源列表与行相交，或依次检查 try 块、finally 块、各 catch。catch 只看块 |
| 5 if | 条件相交且求常量为 null，或递归 then、else |
| 6 for、7 条件循环 | for 依次初始化、条件、更新、体，其他条件循环看条件、体。条件均要求相交且常量为 null |
| 8 foreach、9 synchronized、10 switch 语句 | 被遍历的值、锁、选择表达式分别只看相交，未中再递归体 |
| 11 标签、12 switch 标签、13 空语句、14 其余语句 | 标签递归所属语句，switch 标签和空语句为 false，剩余 PsiStatement 为 true |
| 默认 | 从 firstChild 沿 nextSibling 递归，任一命中即 true |

## JavaLineBreakpointType.canPutAt

* JavaLineBreakpointTypeBase.canPutAtElement 用 PsiManager.findFile。无 PSI、视图文件类型为 XHTML 直接失败。JavaClassFileType 可过，其他需 79 的 DebuggerUtils.isBreakpointAware。LanguageFileType.isJVMDebuggingSupported 为真时通过，JavaFileType 明确返回 true。否则检查 com.intellij.debugger.javaDebugAware 任一扩展。91 取 FileDocumentManager 的文档，缺失失败。此处 PsiInvalidElementAccessException 记录警告并返回 false。
* 128 用 XDebuggerUtilImpl.iterateLine。30、39 取行首和行尾，IndexOutOfBoundsException 直接结束。iterateOffsetRange 重取文档的 PSI，缺失无结果。从行首开始，当偏移严格小于行尾，58 以 findElementAt 取叶。缺失或长度非正前进一位，否则 84 调处理器，返回 false 停止，返回 true 跳到元素结束偏移。
* `lambda$canPutAtElement$0` 忽略空白及自身或祖先属于注释、导入、包语句的元素。候选初始化为当前元素。向上遇修饰符列表径直跳到父，遇隐式类停止。其余逐个要求 textOffset 在零到文档长度之间含两端，且偏移所属行仍相同，才把该元素记为候选并继续向上。136 把最后候选交给 processor。任一成功就记 true 并停止该行，初值 false。
* `JavaLineBreakpointType.lambda$canPutAt$0` 在 1 若处于 dumb 模式直接成功。字段要有初始化式且其类型不等于 PsiTypes.nullType()，64 常量求值为 null 才成功。方法须有主体，117 取直接语句，非空且首句 textOffset 有效、153 为当前行才成功。其余候选直接成功。该行逻辑同时用于原语句每一行和最终锚点行，和上面的查找首行逻辑不可互代。

## Rust 对应与未决

`crates/inspect/src/console.rs::eligible` 对直接 lambda 父向上至多 64 层，对前后兄弟各至多 128 次。裸 if 只认有 else 的 then，普通块或构造器体看后继是否具名或分号，方法和构造器体另允许存在前驱。没有按上面的语句类型、条件常量、行与 PSI 重新选锚点，也没有同一套停止与兜底分支。实际注入视图的文档映射、非 Java 文件类型扩展、调试器状态重定位和文件并发变化需另查。本页只核实静态决策。
