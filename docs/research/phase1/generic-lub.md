# 最小上界与最大下界

IU-263.8311.190。`GenericsUtil` 的两个方向既进入[变量求界](inference-bounds.md)，也参与类型合并与捕获。这里 LUB 指最小上界，GLB 指最大下界，偏移分别相对各方法起点。

## 顶层与递归入口

`getGreatestLowerBound` 任一参数缺失在 9 返回 null。若有 Object，取另一项并在 28 或 53 对空性做 meet，其他在 72 创建[交集](inference-bounds.md)。

公开 `getLeastUpperBound` 先拒绝非空值类型的 primitive。遇到 nullType 则把另一侧改成 NULLABLE_MANDATED。相等时 join 两侧空性，未改变就保留左侧对象。剩余情况在 97 用一个 LinkedHashSet 记录比较中的类型对，进入私有重载。这个递归重载不会重走上述前置判断。

* 按先后对两侧解开捕获上界、析取类型的 LUB、通配符的 extends 界。双数组在 164 递归合并组件。任一组件是 primitive 且结果为 Object 时，258 以结果、Cloneable、Serializable 为序建交集，其他结果升一维数组。
* 左侧交集在 342 对每一分量和右侧递归求 LUB，用 LinkedHashSet 保序去重，377 建交集。仅右侧是交集就在 400 交换。单数组路径把数组放左侧，976 先用 Serializable、Cloneable 建交集再递归，顺序与双数组的特殊处理不同。
* 两类类型先 `resolveGenerics`，有一方无类声明在 483 返回项目全域 Object。488 求共同父类。两类已解析而共同父类为空则用左类型作用域的 Object，空性取两者 join。其他未识别组合在 1010 用全域 Object。

## 共同声明与投影

`getLeastUpperClasses(A,B)` 在 A 继承或等于 B 时只返回 B。否则对 A 做深度遍历。有 B 继承当前节点时 13 交给 `addSuper` 并停止该支，否则按 20 取得的 `getSupers` 顺序继续，以 visited 去重。`addSuper` 在 29 检查集合中有无更具体或相同的节点，若有就返回。39 检查新项是否更具体，48 删除被覆盖项，58 把新项加至末尾。

私有 LUB 在 598、614 将两类各自投影到每个共同声明 G，构造两份 G 类型作为有序对，开始迭代形参前保存是否已在 compared。699、710 从双方替换器取实参。任一缺失写 null。两方存在而先前已比较时 737 写无界问号，否则先把类型对记入 compared，再在 765 调用 `getLeastContainingTypeArgument`。内层 finally 记录参与的类型对，外层在 859、873 正常和异常出口统一从 compared 移除。一个声明的各形参共享进入循环之前的判定。每个结果带相同的合并空性，884 最后建交集。

| 实参组合 | 最小包含实参 |
|---|---|
| 有无界问号 | 原无界通配对象 |
| 都 extends | 85 对两上界取 LUB 后构造 extends |
| 都 super | 99 对两下界取 GLB 后构造 super |
| 一个 extends 一个 super | 两界相等用界本身，否则 119 无界 |
| 一个通配，一个普通 | 必要时 181 交换。140 对 extends 和普通取 LUB，161 对 super 和普通取 GLB，保留通配方向 |
| 两个普通 | 相等保留首项，不等 203 构造 extends LUB |

## 析取缓存和 Rust 对照

`PsiDisjunctionType.createDisjunction` 单项直接返回，多项持有只读列表。构造器创建 CachedValue，`lambda$new$0` 从首项起在 47 逐项合并，失败在 69 改为全域 Object 并停止，89 依赖 PSI 的 MODIFICATION_COUNT。析取本身的空性固定为 NOT_NULL_MANDATED。单独的 `flattenAndRemoveDuplicates` 递归展平，以有序集合去重，在可变列表中删除能赋给另一项的较具体项。

`crates/java/src/resolve/types/lub.rs` 中 `call_result` 从首项折叠，`Join::lub` 用节点和深度 24 预算。`join` 对 null 复制另一侧，双数组和单数组共用 Cloneable 在前的 `array_bases`，类分支按双方 lineage 和投影找共同声明。`argument` 把普通结果中的 extends Object 折为无界。这里需分别复核空性、递归中已比较的投影对、作用域、交集顺序和通配对象身份。尚不能将结构差异直接判为用户可见的差异。
