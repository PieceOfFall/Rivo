# 从预契约还原标准契约

IU-263.8311.190。[轻树解释器](contract-interpreter.md)输出的五种 PreContract，经 `JavaSourceInference.findContracts` 在同一个方法递归保护下依次还原。表达式范围都相对于方法体，恢复失败按[索引一致性](source-inference-index.md)处理。展开为空与范围损坏分开。

## 五类记录

* `KnownContract` 直接返回单项。`PreContract.negate` 默认包为 NegatingContract，已知条款的重载直接用 `PreContractsKt.negateContract`，只取布尔返回的反值，其他返回 null。`NegatingContract.toContracts` 先展开内部条款，再逐个做同一过滤。
* `MethodCallContract` 恢复普通 PsiMethodCallExpression，解析目标。在源码推断栈中、自身、无目标或未确认返回非空时没有结果。只有其他非空目标才把每份输入状态变成返回 `!null` 的标准契约。这里没有映射该目标自己的全部契约。
* `SideEffectFilter` 依序恢复初始化表达式，有任一个 `SideEffectChecker.mayHaveSideEffects` 给真就丢弃整批，否则按序展开内部预契约并拼接。构造时传来的初始化列表未做防御性复制。
* `DelegationContract` 用于被识别的单句委托，处理完整约束和返回位置，过程见下。

## 单句委托

`DelegationContract.toContracts` 69 按范围恢复方法调用，107 用 `resolveMethodGenerics`，122 取目标元素。不是方法、是调用者自身、或 183 发现已经在推断栈中都返回空。取目标形参、调用实参、去括号的限定对象和替换器。

1. 261 调 `MethodCallInstruction.isVarArgCall`。固定参数方法给假。可变参数方法若实参数大于形参数，或恰少一个则给真。等长且至少一项时，最后实参类型存在且不能赋给替换后的最后形参类型才给真。其他情况给假。
2. 268 取目标的[方法契约](method-contracts.md)，271 先转成不相交的标准契约。转换失败为 null 时直接退出。287 用 `MethodUtils.isEquals` 识别名字为 equals、返回原始 boolean、唯一参数 java.lang.Object 的方法。限定表达式为引用且 306 解析到 `java.lang.Boolean` 的 TRUE 或 FALSE 字段时，按该布尔约束生成返回 true、相反值返回 false 两项，若首实参类型不是基本类型，再加 null 返回 false，替代原表。
3. 692 每条独立转换，失败跳过。777 至 780 只从尾部连续移除返回 ANY 的条款。814 若目标 `NullableNotNullManager.isNotNull`，846 追加一条调用者全 ANY 条件、返回非空的条款。这一步没有要求现有条款都为非平凡条件。
4. 之后还经过调用者[折叠、装箱和方法兼容性](source-inference.md)，所以此处的临时条目不能直接当成最终注解。

## 实参和返回映射

`convertDelegatedMethodContract` 用调用者形参数创建全 ANY 数组。按目标契约的参数位置遍历。当前位置没有实参时丢弃本条，这一检查在 ANY 判断之前。ANY 跳过。可变调用且位置已达最后一个形参时，要求 null 的条款丢弃，否则停止继续检查约束。

其余实参去括号后，只有无限定的引用能解析为调用者参数表内的形参，才按其实际序号调用 `withConstraint`，矛盾丢弃。未映射为形参时必须由 `getLiteralConstraint` 给出恰好相等的值。字面量沿用轻树 token 规则，new、多元表达式和函数式表达式为非空。其他无匹配值。

返回值本身是布尔常量时才按委托标志取反。返回 paramN 用对应调用实参映射，返回 this 用限定表达式映射，其他值保留。`mapReturnValue` 先去括号，依次匹配调用者形参、字面量的实际值、无限定的 PsiThisExpression、new。字面量 null、true、false 直接保留，其余给非空。剩余在 143 询问 `NullabilityUtil.getExpressionNullability`，只把确定非空变成 `!null`，其他包括缺限定对象都给 ANY。

Rivo 对照 `crates/java/src/navigation/java_doc/expressions.rs` 的 `try_delegation`、`convert_delegated_contract`、`guards::disjoint` 及 `filter_contracts`。Rust 当前转换函数的参数不含替换后的目标形参或 varArgCall 位，映射 paramN 用安全下标获取。追加默认非空条款前还有现存条件均非平凡的检查。是否在上游已折叠这些情形，要同目标选择、内置表和返回后处理一起核对。
