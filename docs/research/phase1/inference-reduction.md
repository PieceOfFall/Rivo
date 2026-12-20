# 推断约束如何化简以及在哪里停止

IU-263.8311.190。核对 `graphInference.InferenceSession`、`constraints` 下的 `ConstraintUtil`、`StrictSubtypingConstraint`、`SubtypingConstraint` 和 `TypeEqualityConstraint`。数字为各方法独立计算的 JVM 指令偏移。入口见[变量和初始约束](inference-inputs.md)、[类型兼容](inference-targets.md)及[表达式](expression-inference.md)。下文沿构造器的参数位置写 `(T,S)`，即目标在前，来源在后。`null` 指 Java 引用缺失，`nullType` 指 PSI 的空值类型。

## 会话内的先后顺序

* `addConstraint` 先在 5 用 `myConstraintsCopy.add` 查重。重复即返回。27 检查指向忽略树的表达式约束，39 有错误日志，47 向有序的 `myConstraints` 追加。四种二元类型约束要求相同的实际类，按 S、T 各自比较。`ConstraintUtil.typesEqual` 只让缺失值与缺失值匹配，其余还要类型和 `getNullability` 都相等。哈希先 T 后 S。严格子类型的 capture 位不参与比较。表达式兼容约束的键只含表达式和 methodArgument。`apply` 会改写约束持有的类型。
* `repeatInferencePhases` 在 1 化简，13 并入变量边界，任一步失败都返回 false。25 检查已完全并入且下标到达约束表尾才结束，否则回到第一步。
* `reduceConstraints` 从 `myConstraintIdx` 开始，每轮重读主表大小。在 43 给各条 `reduce` 传同一个本批新约束列表。遇到失败在 52 返回，不更新主下标且不把这个列表追加回去。该方法没有撤销先前已调用的 `addBound`。全批成功后以此时的主表大小设置新下标，100 起经 `addConstraint` 逐项并入新约束。由此可区分直接写变量的变化与推迟到下一轮的变化。
* `registerIncompatibleErrorMessage(variables, message)` 按推断变量自己的名字排序，展示时取原始形参名，以逗号和空格相连。空串走 `error.incompatible.type.no.type.variable`，有名走带 `.0` 的键。字符串重载按完整文本 `contains` 去重，保留首录顺序。`getPresentableText` 先用恢复原名的替换器，替换失败返回 null。

## 严格子类型

`StrictSubtypingConstraint.doReduce` 默认允许 capture，具体步骤如下。

1. 6、18 用同一个集合短路收集 S、T 的依赖。两次都未发现依赖时，T 存在就接受缺失的 S 或在 73 求 `TypeConversionUtil.isAssignable(T,S)`。T 缺失的代码分支要求 S 缺失或为 Object。须同时看 `collectDependencies` 对 null 返回 true 的约定，不能把所有语法分支都视作可进入。
2. 存在依赖时拒绝缺失的 T 和 nullType 目标。S 是 nullType 则在 T 为变量时于 139 给 T 记 S 下界，然后成功。S 缺失或 T 为 Object 也通过。恰一侧是 void 则失败。
3. S 是会话变量时，在 229 给 S 记上界 T，在 234 记录使用处空性。若 T 也为变量且 S 空性已知、来源不属于 `NullabilitySource.ExtendsBound`，再给 T 记 S 下界。否则走到 T 单独为变量的路径，在 277 给 T 记 S 下界。两个方向的主边界都经过 `adjustBoundNullity`，两端同为 NULLABLE 时把待加的界改为 UNKNOWN。
4. T 为数组，S 必须为数组或捕获上界为数组。组件都非 primitive 时按原 capture 继续严格子类型，否则要求来源是与目标相等的 primitive 组件。
5. T 为类，解析不到声明就失败。若声明是类型形参，S 为直接含 T 的交集即通过，否则只在存在合成形参的推断下界时生成 `Strict(下界,S)`。普通类面对数组来源在 565 走 `T.isAssignableFrom(S)`。
6. 579 的 `getSubclassType` 对交集按顺序取首个继承或就是目标的类分量，普通类直接返回，捕获类型沿 `getUpperBound(capture)` 取类或递归处理交集。找不到或解析不到 S 类就失败。T 为 raw，或允许 capture 且所选 S 类型为 raw，647 只判断 `isInheritorOrSelf`。
7. 708 将 S 类直接声明的形参逐个 `substituteWithBoundsPromotion` 并写回替换器，751 用 `getClassSubstitutor` 投影到 T 类，失败即拒绝。按 `PsiUtil.typeParametersIterable` 遍历 T 类形参，双方替换恰一侧为 null 则失败，否则在 852 生成 `SubtypingConstraint(Tsub,Ssub)`，包括双方均缺失的路径。
8. T 为交集时给每个分量各加一条严格约束。T 为捕获类型时，仅下界不为 nullType 才在 961 生成 `Strict(下界,S)`。其余到达末尾的目标通过。失败时 `reduce` 用本次收集到的依赖与 `type.conforms.to.constraint` 登记错误。

## 类型实参包含

`SubtypingConstraint.doReduce` 生成的所有严格子类型都显式关闭 capture。失败用会话全部变量和 `type.can.be.converted` 登记。

| T | S | 结果与指令位置 |
|---|---|---|
| 无界问号 | 任意 | 成功 |
| extends U | 非通配 | 203 严格 (U,S) |
| extends U | 无界问号 | 82 严格 (U,S 的 extends 界) |
| extends U | extends V | 114 严格 (U,V) |
| extends U | super V | 164 相等 (U,T 作用域的 Object) |
| super U | 非通配 | 302 严格 (S,U) |
| super U | super V | 277 严格 (V,U) |
| super U | 其余通配 | 失败 |
| 非通配 | 通配 | 失败 |
| 非通配 | 非通配 | 340 相等 (T,S) |

## 类型相等

`TypeEqualityConstraint.reduce` 先处理双通配。均无界就成功。一个无界、另一个 extends 时比较无界侧的 extends 界与另一侧的界。两个 extends 或两个 super 则比较两界。剩余含通配的组合进入不兼容错误分支。

双方都非通配且 310、321 判断均为 proper 时直接 `Comparing.equal`，失败在 375 登记不兼容的相等约束。否则任一缺失或 nullType 拒绝。S 是变量且 T 非 primitive 时 453 写 EQ，反向在 493。两个类在 572 以 PSI 元素等价为前提，遍历目标声明的形参，双方替换非空再逐项比较，双空略过，单空在 736 报错。两数组生成组件相等约束。其他无法化简的路径在 838 用全会话变量登记失败。

## Rust 对照与后续依赖

`crates/java/src/resolve/diamond/constraints.rs` 的 `argument` 对名为 `<null>` 的类型直接成功。`reduce` 递减预算，按形参槽位存一个 equal 和上下界列表，按 `projected_super` 递归对照实参。`conversion/bounds.rs` 另有边界转换检查。这两处无法证明有相同的延迟约束批次、使用处空性、失败后进度和错误首录顺序。还要分开核对边界并入、附加约束调度、变量求解和类型转换内部。此处未进行行为验证。
