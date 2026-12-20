# Java 调用结果的空性扩展

IU-263.8311.190。[方法类型求值](call-expression-type.md)的 217 调 `JavaExpressionTypeNullabilityPatcher.patchTypeNullability`。静态初始化的 ldc 为 `com.intellij.java.expressionTypeNullabilityPatcher`。19 用 `getExtensionsIfPointIsRegistered` 枚举，50 调各实现，72 返回首个非空结果，85 无命中保留原类型。`JavaPlugin.xml` 有下列两条注册，实际载入顺序仍以扩展点为准。

| 类 | 进入条件 | 返回 |
|---|---|---|
| StreamNullabilityPatcher | 类型是 PsiClassType，表达式是方法调用。46 匹配 java.util.stream.Stream 的实例 filter 或 takeWhile，声明参数一个。68 还要求首个实参是排除 null 的函数。75、94 校验结果类限定名也为 Stream | 仅当结果类型有一个类型实参，在 128、131 把该实参改为 NOT_NULL_KNOWN，134 以结果类重建 |
| AssertNullabilityPatcher | 同样的类类型与调用条件。46 匹配 org.assertj.core.api.AbstractAssert 的零参实例 isNotNull，55 取结果类且要求存在。未要求结果类名与声明类名相同 | 仅当结果类型有一个类型实参，在 93、96 改成 NOT_NULL_KNOWN，99 重建 |

两者操作的是**返回类型中的实参**，不能把这个结果直接当成调用前所有相关表达式都非空。

## 匹配调用

`CallMatcher.Simple.test` 先筛引用名。设配置形参数为 p，正数时少于 p−1 个实参立即失败。79 必须解析到方法。要求声明参数数不超过实参数加一，121 是变长调用或数量完全相同。139 再调用 `methodMatches` 比方法名、所属类、static 条件和参数列表。两处配置均为 INSTANCE，要求非 static 并经 InheritanceUtil 检查声明类。parameterCount 创建按长度填充的匹配表，只约束参数数目，各槽 null 不限制具体类型。

`MethodCallUtils.isVarArgCall` 解析泛型结果，要求方法声明 varargs 且存在实参表。`MethodCallInstruction.isVarArgCall` 中，实参数更多或正好少一个在 36 接受。正数且两边数量相等时，要求末实参类型存在且 86 替换后的最后形参类型无法直接接受该实参。其他情况返回 false。

## Stream 的谓词

`ExpressionUtils.isNullFilteringFunction` 在 10 去括号。lambda 须恰有一个参数。56 从表达式体、单条 return 或表达式语句的块中取单表达式，嵌套单块递归。59 再去括号。

1. 对多操作数表达式，若操作符为 &&，94 反复只取第一个操作数。碰到其他操作符立即在 109 走 `getVariableFromNullComparison(expr,false)`。要求运算为 !=、恰两个操作数、一边类型为 nullType，另一边去括号后为引用且解析到的变量与 lambda 形参对象相同。不会尝试右半边的过滤条件。
2. 剩余路径 124 识别一层前缀逻辑非，去掉操作数的括号并标记期望 null 时返回 true。167 若 instanceof 左侧引用该形参，只接受未取反的写法。`isReferenceTo` 去括号，对局部变量或形参拒绝限定引用。
3. 若为方法调用，201 解析方法，零实参失败，242 交给 `isNullFilteringMethod` 并按契约的参数索引检查实参是否引用该形参。直接传入方法引用时 259 必须解析到方法，284 只接受索引 0 且期望 null 时返回 false。
4. `isNullFilteringMethod` 在 14 要求 `JavaMethodContractUtil.isPure`，24 用该方法及空 call 获取契约。按返回顺序取每条的唯一条件。条件不是单一 ContractValue.Condition 则在 87 **立即失败**。94 要求与 null 相等关系的另一端是 Argument。索引满足调用方谓词时，在 130、133 比较契约返回值与期望布尔量并立刻返回。无匹配则 false。

Rust 对照为 `crates/inspect/src/flow/nulls/contracts/assertions.rs` 的断言、`guards.rs` 和 `reads.rs` 的 Objects 路径，以及 `crates/java/src/resolve/types/lub.rs` 的调用结果。检查中的流事实、表达式类型的泛型实参和谓词方法契约应单独核实。纯度和契约来源下接 `JavaMethodContractUtil`。
