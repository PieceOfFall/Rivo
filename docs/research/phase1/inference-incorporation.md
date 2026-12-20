# 边界并入与捕获

IU-263.8311.190。`InferenceSession.repeatInferencePhases` 的[约束化简](inference-reduction.md)之后调用 `InferenceIncorporationPhase.incorporate` 和 `isFullyIncorporated`。本文的偏移相对各方法起点，`Strict(T,S)` 仍按目标、来源顺序。`intellij.java.psi.impl.xml` 中下述两个 registryKey 的声明默认值均为 true，运行期可覆盖。

## 全部边界和本轮变化

`InferenceVariable.addBound` 拒绝直接解析到自身的界。缺失的类型改记为 `PsiTypes.nullType()`。按 EQ、LOWER、UPPER 分开存列表。在 41 用 `indexOf` 查旧项。

* 有并入对象且已有该类型时，空性也相同就返回 false。否则 LOWER 在 128 取 `join`，另外两种在 138 取 `meet`。替换原位置，169 通知并入对象，返回 true。代码比较的是两份输入空性，合并后没有第二次相等性判断。
* 剩余情形追加到列表。有并入对象就在 75 通知它。没有并入对象时，即便找到同类型也仍走追加。`getBounds` 返回列表副本或空列表。
* `InferenceIncorporationPhase.addBound` 另存变量到边界种类再到 `LinkedHashSet` 的本轮变化。`incorporate` 只给实例仍为 nullType、有变化表的变量做普通并入。捕获列表的处理在此循环之外。

`incorporate` 的 152、165、178、191、202 对应以下固定次序。

1. EQ 有变化时，枚举完整 EQ 列表中 i 小于 j 的对。任一侧在变化集合内就加 `Equality(EQ[j],EQ[i])`。
2. 先将 LOWER 与 UPPER 配对，再将 EQ 与 UPPER 配对，最后将 LOWER 与 EQ 配对。最后一组传入的变量为空。每组依次组合变化的左侧与全部右侧、全部左侧与变化的右侧。实际双循环以右侧为外层，两侧都跳过缺失、nullType 和通配符。
3. `javac.unchecked.subtyping.during.incorporation` 启用时，`upDown` 在 151 判断右侧目标与左侧来源的 unchecked 转换。成立就跳过此对，且在来源解析为形参、目标非 proper 时 184 标记 erased。若目标非 proper 且来源为捕获，224 还判断其上界，成立则 234 标记 erased 并跳过。其余对在有当前变量和右侧变量时用 250 修正使用处空性，267 加 `Strict(右,左)`。
4. 有新增上界时 `upUp` 看完整上界列表。`findParameterizationOfTheSameGenericClass` 遍历前后界对。先收前者的父类和自身，再收后者自身和父类，按后者顺序求交。对共同声明用 164、176 投影两边替换器，对其直接形参做 bounds promotion。249 处理每对实参，任一回调返回 false 会在当前类全部形参处理完后由 273 返回该类。`lambda$upUp$0` 对非空且均非通配的实参加相等约束，51 无条件返回 false。因此无形参类可以继续走，遇到首个有形参的共同类即停，即使回调过滤了实参。

## 捕获列表

`addCapture` 顺序保存变量数组与右侧类类型。`forgetCaptures` 在任一所选变量属于某项时移除整项。`collectCaptureDependencies` 收集右侧类型的依赖并加入该项所有变量。

`incorporate` 在 291 查 `javac.fresh.variables.for.captured.wildcards.only`。启用时只留下通配实参，其余按原声明形参加入 restSubst。数量与捕获变量不符便跳过该项。匹配时先建立原形参到推断变量类型的替换器。逐项执行以下判断。

* 非通配实参直接给变量写 EQ。通配实参要求每个现有 EQ 均满足 `isInferenceVariableOrFreshTypeParameter`。此谓词包括推断变量、新鲜形参、与该变量 ORIGINAL_CAPTURE 相等的捕获。575、581 的判断为假时 585 失败。
* 将声明上的 extends 界从左到右取 GLB，再应用 restSubst。下表用 B 表示这个结果经捕获替换器和会话推断变量替换后的类型。无声明界可导致 B 缺失。U、L 各指现有的上、下界。表中“变量”按 `session.getInferenceVariable` 判断。

| 实参 | 约束生成 | 立即失败 |
|---|---|---|
| 无界 | B 存在且 U 非变量则 750 加 Strict(U,B) | 任一 L 满足上面三类谓词，在 794、800、804 失败 |
| extends E | 对非变量 U，声明界为空或仅 Object 时 910 加 Strict(U,E)。其他声明界只在 E 是 Object 且 B 存在时 958 加 Strict(U,B) | 任一 L 满足同一谓词，在 1002、1008、1012 失败 |
| super D | B 存在且 U 非变量则 1115 加 Strict(B,U)。L 非变量则 1176 加 Strict(D,L) | 此分支没有前两行的下界拒绝 |

## 跨变量传递

`isFullyIncorporated` 对尚未实例化的变量 V 在 52 移出当前变化表。115 将变化上界中的其他变量 W 作为接收者，把 V 的变化下界传给 W，并把 W 的所有上界传回 V。135 对变化下界中的 W 做反向处理，传给 W 的是变化上界，传回 V 的是 W 全部下界。两次均以按位或累计新增情况，末尾取反。后面遍历到的变量可能在本轮就读取刚收到的变化。

传递下界时 `withUsageNullability` 保留 nullType。在接收方下界中找首个直接解析到来源变量的使用。使用处为 NOT_NULL 且来源不是 ExtendsBound 时，在 134 把它与待传界的空性 `instantiatedWith`，发生变化才换类型。找到首次匹配就返回。未找到则原样返回。

## 对照

`crates/java/src/resolve/diamond/constraints.rs::equivalent` 在有捕获时保守返回，非空下界要求候选本身出现并满足边界。这里还未见 EQ 列表配对、逐轮捕获约束与跨变量传递的同构过程。求界还依赖变量排序、GLB、LUB、空性合成和共同父类的替换算法。本文只确认调用和控制流。
