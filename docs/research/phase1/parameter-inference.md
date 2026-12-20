# 参数非空推断的语句队列

IU-263.8311.190。`InferenceVisitor.calcData` 在 27、108 调 `ParameterNullityInferenceKt.getParameterNames` 和 `inferNotNullParameters`。这里只生成[源码方法记录](source-inference-index.md)的位图，显式空性和可见性还有[后续判断](source-inference.md)。

## 三份状态

`getParameterNames` 取 PARAMETER_LIST 下按序的 PARAMETER，缺表给空列表。在 126、129 用 PRIMITIVE_TYPE_BIT_SET 查该节点的直接子节点，命中存空位，否则 142 取直接 IDENTIFIER 文本。`LightTreeUtil.firstChildOfType` 只遍历一层。`JavaLightTreeUtil.getNameIdentifierText` 用 RecordUtil.intern。这里没有查询已解析的形参类型或注解。

1. 32 将非空名字放入候选集合 canBeNulls。另设已确认集合 notNulls 和按方法语句初始化的双端队列。候选或队列空即结束。119 从队首取节点。结束时按原形参位置看名字是否在 notNulls 中，设置对应位。
2. `ignore` 去括号，仅对无表达式子节点的引用，从候选移除该名字。`dereference` 去括号，若同样是简单引用，只有成功从候选移除才加入已确认集合。其他非空表达式压到队首继续看。二者都不撤回已确认的值。
3. 下表的展开表示倒序遍历子节点并逐个压到队首，实际取出时保持原顺序。只取一个表达式时按 EXPRESSION_BIT_SET 选直接子节点中的第一个。偏移取自 `inferNotNullParameters`。

| 节点与偏移 | 对队列和候选的操作 |
|---|---|
| 条件表达式、表达式语句 138、149 | 只压入第一表达式，保留原队列 |
| return 189 | 清空队列，只压入返回表达式 |
| for 234 | 清空，有条件先压条件再压第一个语句，所以先处理该语句。无条件展开全部子节点 |
| while 372 | 清空，条件为字面 true 展开全部，否则 509 对条件解引用 |
| switch 语句或表达式 517、528 | 清空。从 CODE_BLOCK 的 SWITCH_LABELED_RULE 和 SWITCH_LABEL_STATEMENT 取 CASE_LABEL_ELEMENT_LIST，检查其中直接字面量。739 存在 null 时 761 忽略选择表达式，否则 775 解引用 |
| 增强 for、if、throw 783 至 805 | 清空，835 解引用首个表达式 |
| 二元、多元 843、854 | 含短路与或运算符只压首表达式，其余展开 |
| 空语句、assert、do while、声明语句、块语句 998 至 1042 | 展开 |
| synchronized 1123 | 1148 先解引用锁，1176 再把代码块压到队首。若锁是复合表达式，代码块会先于已入队的锁继续处理 |
| 字段、参数、局部变量 1189 至 1211 | 从候选去掉声明名，压入第一表达式 |
| 表达式列表 1278 | 1354 先对所有直接表达式执行 ignore，再反序逐个压入这些表达式 |
| 赋值 1430 | 1451 忽略左值，再展开整个节点 |
| 数组访问 1526 | 按表达式子节点原序逐个 1602 解引用。简单名立即处理，多个复杂子项在队首的次序会反过来 |
| 方法引用、普通引用 1616、1627 | 1652 解引用限定表达式 |
| 类、方法、lambda 1660 至 1682 | 不进入内部 |
| try 1696 | 1707 清空。若 catch 可捕获空指针异常则结束该分支。否则 1882 逐个压入资源列表，1915 再压主体块，主体先出队。没有继续访问 catch 或 finally 的路径 |
| 其他节点 1926 | 若属 JAVA_STATEMENT_BIT_SET 则 1939 清空，否则展开 |

`canCatchNpe` 从各 CATCH_SECTION 的参数取 TYPE。若直接 Java 代码引用有标识符，查 Throwable、Exception、RuntimeException、NullPointerException 及各自 java.lang 全名组成的集合。没有名字时递归检查子 TYPE，任何一项符合即可。这里没按工程类层级求子类型。

## Rust 对照

`crates/java/src/navigation/java_doc/expressions.rs` 的 `infer_source` 在已有声明或默认信息时可把参数名置空，基本类型也会先处理。IDEA 建位图阶段按轻树直接子节点筛选，读位和组装注解时另判类型与显式信息。`infer_not_null_parameters`、`ignore_param`、`dereference` 有对应候选、已确认与队列。

三处可以从代码直接看出操作顺序差异。Rust 的 try 先压主体再压资源，同步块先压主体再处理锁，数组访问先处理下标再处理数组。IDEA 在对应节点按上表次序执行。Rust 的 `try_catches_npe` 对完整 catch 参数文本拆词，IDEA 在类型节点上查询。单个简单引用未必体现次序差异，复合子节点、清空队列和同名忽略可能影响最终位图。尚无本轮运行结论。
