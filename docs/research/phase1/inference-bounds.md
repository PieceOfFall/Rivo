# 求界、实例化与错误恢复

IU-263.8311.190。`InferenceSession.doInfer` 的 275 进入 `resolveBounds`。见[分组顺序](inference-order.md)和[并入](inference-incorporation.md)。指令偏移按所在方法计。下文区分 Java null 和 `PsiTypes.nullType()` 哨兵。

## 一个分量的处理

`resolveBounds` 复制待解列表，循环外计算一次依赖表。每轮在 49 选择一个分量，98 对每项求相等界。没有相等界的项进入 unresolved，混合分量把这些项稳定地移到最后。

1. 177 只在 unresolved 中查捕获。若没有，187 普通 `resolveSubset`。处于 erased 状态时先把组内每项映为 Java null。逐个使用已有实例或求一致性，结果非 nullType 时写入替换器。已登记错误时不再进 204 的 `hasBoundProblems`。没有错误且后者找到问题才丢弃本次替换，把整组作为 unresolved。普通替换被接受时 229 移出整组。
2. `hasBoundProblems` 略过已有实例、带 ORIGINAL_CAPTURE 或替换到 fresh 形参的变量。`GenericsUtil.findTypeParameterBoundError` 在 2 取替换，空则无错误，有上下文时 23 捕获顶层通配。super 通配跳过。逐个替换上界，非空时 95 以允许 unchecked 的模式检查，103 返回首个不接受该实例的上界。
3. 有捕获或普通替换被丢弃时，先在 unresolved 副本中剔除嵌套会话变量。确实移除了项，才从总列表一并移去嵌套变量。296 尝试 `initFreshVariables`，失败在 302 退出。309 遗忘涉及所选分量的捕获，313 重跑化简和并入，失败在 319 退出。成功回到同一待解列表继续选择。
4. 列表清空后才遍历替换映射。推断变量在 396 先写实例，404、411 比较其 call context 与本会话上下文的对象身份。不相同就跳过现场更新。相同时取原形参，其他普通形参直接用自身，在 443 写回 site substitutor。早退后的 `prepareSubstitution` 另见[会话入口](inference-container.md)。

## 合成形参

`initFreshVariables` 分两遍。先用同一个唯一名生成器按原名建 PSI 形参，组装变量到这些形参类型的替换器 Y。再逐项以 `Y.putAll(已有替换)` 在 165 合并上界，允许包含非 proper 项。174 只用已有替换合并下界。下界为 nullType 时依 `inferLowerBoundForFreshVariables` 选上界或 Java null。否则 222 检查新形参 extends 列表能否接受该下界，有一项失败即返回 false。

269、278 分别通过 `TypeConversionUtil` 设置合成上下界和原始上下文。`setInferredBoundsForSynthetic` 断言非物理形参，写入 UPPER_BOUND 和 LOWER_BOUND 用户数据。`isFreshVariable` 检查 ORIGINAL_CONTEXT 非空，`markAsFreshVariable` 写入的值就是传入的 context。随后把合成形参类型作为 EQ 加入原变量，未产生变化在 306 返回 false。

## 逐项合并与一致性

`composeBound` 按边界列表顺序调用 `substituteNonProperBound`。先收依赖，把已有实例覆盖进替换器再替换。默认排除非 proper 项。第一项作为累积值，之后 LOWER 取 LUB，UPPER 取 GLB，EQ 要求 `Comparing.equal` 并保留前者。合并返回 Java null 或没有可用项时返回 nullType。

`checkBoundsConsistency` 的顺序决定首个错误。

* 3 取 EQ。非 nullType 的 primitive 立即在 24 返回 nullType。28 取 LOWER，无 EQ 时 53 以 SUBTYPE 交给策略调整。61 取 UPPER。
* 有 EQ 时，若解析到 fresh 形参且其合成上界与 ORIGINAL_CAPTURE 的上界相等，恢复原捕获。141 先允许 unchecked 对每个 proper 下界检查能否赋给 EQ，失败在 170 登记相等界与下界冲突并返回 nullType。存在下界时 202 合并二者空性。214 再禁用 unchecked 检查，不通过就在 221 标记 erased。无 EQ 则选择下界。
* 选择结果为 nullType 时，throws 变量、策略允许且上界符合 `isThrowable`，284 生成项目全域的 RuntimeException。该判断排除 Object 和非 proper 项，其余必须只含 Exception 或 Throwable 且至少有一项。否则原始上界列表恰一项时取 318 的策略结果第一项，其他数量直接用合并上界。
* 从上界得到交集且尚无错误时，354 先取两个非接口类互不继承的冲突。361 非空直达 405。为空才在 378 查共同泛型类的非空替换实参是否不等。命中取交集显示文本，392 跳 405。381 未命中才在 400 调 `getConjunctsConflict`，按有序分量对查至少一方没有解析为类的情况，包括可证不同的数组和有具体类对端的捕获。后者要求对端非接口非形参，且捕获非 super 或对端无法接受其下界。任一冲突在 438 登记后返回 nullType。
* 已有非 nullType 选择时走 448。逐个 proper 上界，在没有历史错误的前提下，以对象身份比较选择结果与下界。不同则 511 检查上界能否接受结果，失败登记 EQ 与 UPPER 冲突。相同则 599 对每条 proper 下界分别检查，失败登记 LOWER 与 UPPER 冲突。末尾结果仍为 nullType 时 679 登记不兼容上界。
* `incompatibleBoundsMessage` 使用原形参名和两组按原顺序展示的边界。逐个替换，缺失时用原界，再恢复名字。`DefaultParameterTypeInferencePolicy` 的调整保持输入，无约束结果为给定上界与 SUBTYPE。基类允许 throws 回落到 RuntimeException，默认不给 fresh 变量推下界。其他调用者传入的策略须独立处理。

## 交集身份与 Rust 对照

`PsiIntersectionType.createIntersection` 默认展平，以 LinkedHashSet 递归收集。多项时对照完整快照，遇到另一对象能赋给当前项就移除当前项，只有当前项为 raw 类才放行 unchecked。若全部移除，补回快照第一项。单项直接返回。相等性逐位置比较，哈希和代表类型只用首项。空性来自 `TypeNullability.intersect`，更新空性后用 `createIntersection(false,...)` 保留分量排列。

`crates/java/src/resolve/types/inference.rs::upper_bound` 排除 Object、拒绝未知和超过 64 项的边界。`intersection` 逐步维护已保留列表，借助转换或投影比较并删除冗余项。与上述完整快照、空性和冲突优先级的等价性仍未确认。还需核对 LUB、GLB、类型区分、可赋值性与替换器内部。
