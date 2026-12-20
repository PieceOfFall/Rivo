# 初始化表达式的副作用过滤

IU-263.8311.190。[预契约展开](precontract-expansion.md)的 `SideEffectFilter.mayHaveSideEffects` 恢复 PsiExpression 后调 `SideEffectChecker.mayHaveSideEffects(PsiExpression)`。这里没有使用只关心非局部副作用的重载。

## 先确定被过滤的批次

`ContractInferenceInterpreter$CodeBlockContracts.registerDeclaration` 在 67 读取 varInitializers，73、76 加入每个局部初始化表达式的相对范围。`addAll` 仅在非空批次且已有初始化式时于 45 读这个列表，49 构造 SideEffectFilter。其构造器在 18 直接保存传入对象，23 保存条款，二者都没有复制。后续登记初始化式时，在同一个 CodeBlockContracts 内此前创建的过滤器也能看见追加项。已有直接加入的未包装条款不会被追溯包装。每个新块递归创建自己的累积表。

`SideEffectFilter.toContracts` 对所持范围依次恢复，任一可能有副作用即返回空表。该过滤发生在预契约展开时，不会回头触发[解释器](contract-interpreter.md)的默认返回值逻辑。序列化时写当时的范围表，读取后无须依赖原列表对象共享。

## 三态访问器

`SideEffectChecker$SideEffectsVisitor` 默认从 NO 开始，忽略谓词恒假。`addSideEffect` 对 NO 或被忽略的元素返回假，访问器可继续下钻。UNSURE 只替换 NO，YES 可以覆盖前两者。只求判断时遇 YES 停止遍历，收集模式则追加元素。命中 UNSURE 也返回真，所以不进入该调用内部，但仍可能从后续兄弟节点升为 YES。`mayHaveSideEffects` 对 UNSURE 和 YES 都给真。

* 赋值、++、-- 视为 YES。new 走 [MutationSignature.fromCall](mutation-signatures.md)，纯或透明给 NO，有变更给 YES，其余 UNSURE。
* 方法调用先解析，目标未知给 UNSURE。`getMethodSideEffect` 在 17 先[查 getter 字段](property-fields.md)，命中就按 volatile 给 YES 或 NO。47 再判异常副作用，有则 UNSURE。67 取方法变更签名，纯给 NO。92 有任何变更或 99 查到 setter 字段给 YES，其余 UNSURE。
* `mayHaveExceptionalSideEffect` 对方法名以 assert、check、require 开头，或所属类继承 `org.assertj.core.api.Descriptable` 给真。其他取无调用现场的 `JavaMethodContractUtil.getMethodCallContracts`，任一 fail 条款且该条款所有条件都不属边界检查才算。`ContractValue` 默认不属边界，Condition 只对 LE、LT、GE、GT 返回真。空条件的 fail 也会命中。
* 类和 lambda 不下钻。普通变量声明、throw 算副作用。模式变量声明不在普通变量路径处理。instanceof 用 `JavaPsiPatternUtil.getExposedPatternVariables`，第一项的声明范围在检查起点之外才计入。break、continue、yield 跳转目标缺失或超出起始元素才记入。return 在起点的父节点为参数列表所有者时例外。
* `getExposedPatternVariables` 向上越过括号，父节点必须是逻辑非、短路与或、三元、if、条件循环或 switch 箭头规则。向下剥括号和 !，遇短路与或逐项遍历。类型测试模式取声明范围超出当前作用域的变量。解构模式要能解析类且 record 分量个数非零、与内部模式数相同，按位置递归。缺外层变量时可创建用于关联的临时变量，最终筛掉 fake 项。

相邻的 `mayHaveNonLocalSideEffects` 会另忽略 continue、return、throw、局部声明及左值或一元操作数解析为局部量或参数的修改。不可用它替代这里的调用。

Rivo 对照 `crates/java/src/navigation/java_doc/expressions/effects.rs` 的 `Pending`、`filter_contracts`、`may_have_effects`。Rust 为每个声明保存从当时条款数到本块结束的区间，而 IDEA 已经包装的较早批次可见后来的初始化式。Rust 对纯方法的异常还检查前缀和返回 fail 的条款，此处未区分上面的边界条件。实际影响还取决于上游条款是否存在、访问器识别及消费者过滤。
