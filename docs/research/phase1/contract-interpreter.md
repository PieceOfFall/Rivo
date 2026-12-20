# 轻树上的预契约解释器

IU-263.8311.190。[源码索引](source-inference-index.md)的 `InferenceVisitor.calcData` 调用 `ContractInferenceInterpreter.inferContracts`。方法体取直接属于 JAVA_STATEMENT_BIT_SET 的子节点，形参表取直接 PARAMETER。此处记录的 PreContract 还需要在 PSI 展开才能进入[源码方法契约](source-inference.md)。

## 三个入口选择

1. 语句为空返回空表。只有一条时，42 先 `handleSingleStatement`。return 的首表达式直接为字面量时返回空表并结束。其他 return 尝试 `handleDelegation`，表达式语句只有直接是方法调用才尝试。委托剥括号，逐层 ! 反转标志，遇方法调用记表达式范围和反转位，其他给 null。这里 null 表示未处理，空表则已经处理。
2. 77 以一个全 ANY 约束向量为初始状态执行 `visitStatements`。形参数决定向量长度。每个块持有预契约累积表和局部初始化式范围表。`CodeBlockContracts.addAll` 忽略空批次。没有初始化式时直接追加，有则用 SideEffectFilter 包住整个批次。`registerDeclaration` 只追加有初始化式的局部声明。构造器直接保存该列表引用，未见在这里复制快照。
3. 累积为空在 92 进入 `getDefaultReturnValue`。返回访问器从 fail 起步，忽略 CLASS 和 lambda。只认剥括号后的 new、this 及没被赋值的形参。首次返回确定值，后续返回不一致改为 ANY。赋值、后缀和前缀 ++、-- 把左侧或操作数去括号与非基本强转，若是形参记入位图，已决定返回该形参时改为 ANY。最终既非 fail 也非 ANY 才建一条全任意条件的 KnownContract。

## 语句控制

| `visitStatements` 中的调用 | 处理及后继 |
|---|---|
| 71 块 | 递归处理块，加入结果，结束当前序列 |
| 99 至 197 if | 求条件，用已知返回 true 的约束递归第一分支。false 约束若有 else 则递归该分支并结束当前序列，无 else 时用它继续后续语句 |
| 231、237 while | 只以条件能返回 false 的约束继续后续语句 |
| 263 throw | 对每个状态生成 fail 并结束 |
| 289、292 return | 加入返回表达式的预契约并结束 |
| 317 至 340 assert | 只对条件可为 false 的状态生成 fail 并结束 |
| 370 声明 | 登记初始化式，继续 |
| 396、399 do while | 递归内部直接语句并结束 |
| 其他 | 停止当前序列，不跨过去猜后续 |

`antecedentsReturning` 先过滤成 KnownContract，只取返回值相符的约束数组。未还原的委托、条件调用和副作用过滤结果不会在这里直接当成已知条件。

## 表达式和约束

`visitExpression` 缺表达式、无状态或输入状态数大于 300 时给空表，44 是 300 的比较常量。这个界限作用于每次表达式求值。`resolveParameter` 只接受没有子表达式的引用，取标识符按声明序找同名形参。`withConstraint` 对已有同值复用原数组。如果新值有不同的反值且旧值恰是反值则失败，否则克隆并覆盖该位。

* 三元必须有三个表达式，先求条件再按 true、false 的前件分别求两支并顺序拼接。括号与非基本强转递归。逻辑非调用每个 PreContract 的 negate 并过滤 null。instanceof 对能识别的形参仅添加形参为 null 时返回 false 的条款。
* new 和 this 直接记录各自返回值。方法调用记 MethodCallContract，带范围与所有当前约束。字面量按首 token 取 true、false、null，其余为非空。能识别的形参已有 true、false、null 时沿用其值，其他状态下若形参 TYPE 里直接有 boolean 关键字则依次尝试 true、false 两个分支，否则返回该参数。无法识别返回空表。
* `visitPolyadic` 有加号即给所有状态非空。两个操作数的 ==、!= 走 `visitEqualityComparison`，先试左形参右字面量，失败交换。非空字面量只在形参非基本时给形参为 null 的相反结论。其他字面量先约束其本值再约束反值，返回分别由比较符及其反向决定，矛盾项过滤。
* && 和 || 走 `visitLogicalOperation`。逐个操作数收集确定短路的已知结果，与运算收 false，或运算收 true。其余用返回相反值的约束进入下一项，末尾再把剩余状态转成相反值。其他二元和多元操作不给条款。

Rivo 对照 `crates/java/src/navigation/java_doc/expressions.rs` 的 `infer_contracts`、`visit_statements`、`visit_expr`、`literal_constraint`、`with_constraint`、`antecedents_returning` 和 `default_return_value`。表达式也有 300 限制。该语句 match 未列 while、do while 和 assert，落在停止分支。单返回调用在尝试委托前还有 `is_jdk_new_factory`。需沿委托目标和内置方法选择继续核对，不能由函数名或相同上限推断整个逻辑一致。
