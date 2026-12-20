# 类型替换与形参身份

IU-263.8311.190。`PsiSubstitutor.EMPTY` 从 `EmptySubstitutor` 的 Holder 获取单例，`PsiSubstitutorFactoryImpl` 的三个入口均构建 `PsiSubstitutorImpl`。投影、[通配捕获](wildcard-capture.md)和[推断](inference-bounds.md)共用这些实现。偏移按各方法计算。

## 形参遍历和键

`PsiUtil.typeParametersIterable` 先当前 owner，后外层。**同一 owner 内从最后一个形参到第一个**。先收本层，再遇到 static 就停止。局部类向上找最近的 PsiTypeParameterListOwner，其他取 containing class。`typeParametersIterator` 直接使用该顺序。声明上的 `getTypeParameters()` 数组仍为正序。

`PsiSubstitutorImpl.PSI_EQUIVALENCE` 按形参名取哈希。对象相同直接相等。不同对象有缺失或任一为 InferenceVariable 就不等。其他先比较名字和声明序号，随后接受共享非空 ORIGINAL_CONTEXT 对象的 fresh 形参，或要求 owner PSI 等价。`getFromMap` 在 30 对允许委派的 LightTypeParameter 取 delegate，39 使用 voidType 作缺键哨兵。

| 状态 | 形参重载 | 类型访问器 |
|---|---|---|
| 空替换器 | 为原形参构造类类型 | 保留输入对象 |
| 键不存在或取到 voidType | 为该形参构造类型 | 保留原引用类型 |
| 显式 null | 返回 null | 先返回 null，由最外层决定是否作 raw 恢复 |
| 显式类型 | 直接取映射 | 视 ignoreNullity 决定使用处空性如何合入 |

`put` 用不可变映射的 with 返回新替换器。`putAllInternal` 按类直接形参正序配对，缺少实参在 154 显式写 null，多余实参不用。`putAll(another)` 在接收方为空时返回 another，传入方为空时返回自身，其余合并 map。`hasRawSubstitution` 只要某处有 null 就为真。`PsiUtil.isRawSubstitutor` 还要依上面的 owner 遍历找到实际替换为 null 的形参。`isValid` 同时检查键和非空值，`ensureValid` 逐个验证非空值。

## 类型访问器

`doSubstitute` 对缺失输入返回 null，校验后 21 执行 `SubstitutionVisitor`，31 对外部结果作最后恢复。内部递归使用 `accept` 及 `PsiTypeMapper.mapType`，并不逐层调用外部恢复。

* `visitClassType` 未解析时保留原类类型。解析到形参时按上表取值，未忽略空性且有映射时 95 对捕获取转换后空性、其他取自身空性，98 以原使用处 `instantiatedWith` 后 101 回写。普通类经 `processClass` 创建新的 immediate 类型，保留语言级别、注解提供者、PSI 上下文和外部空性。
* `processClass` 每层按声明数组正序取原替换。空性精确等于 UNKNOWN 时 89 补形参空性，109 再递归替换，122 即使为 null 也写入。沿非静态 containing class 上行，到末尾 170 创建替换器。此处不使用逆序的 `typeParametersIterable`。
* `visitWildcardType` 无界返回原对象，有界先映射界。缺失则传出 null，nullType 直接返回。嵌套通配有界时去掉内层方向，按外层方向重新构造，无界时采用内层的 unbounded。`rebound` 遇到 extends Object 在 63、70 变无界但保留新界空性，其他在 87、104 构造 extends 或 super。
* 继承自 `PsiTypeMapper` 的数组与变长参数映射组件，缺失则失败，同一对象则复用，否则带原注解提供者重建。数组另保留容器空性。primitive、捕获和 diamond 直接保留。交集和析取任一分量失败则整体失败，交集重建时显式关闭展平。
* `correctExternalSubstitution` 仅当访问器返回 null 才处理原始类型。数组与变长参数递归重建。类解析失败保留，普通类用工厂按声明建类型。若为形参，用首个 extends 类型作递归保护键再替换，无显式界则在形参作用域取 Object。

`substituteWithBoundsPromotion` 另走形参重载。只有替换为非 super 的通配才在 40 调 `captureUpperBound`。得到通配直接返回，得到捕获且其通配非 super 则返回原通配，其他非空结果在 98 变成 extends，空结果保留原替换。

## Rust 对照

`crates/java/src/resolve/types/generics.rs::class_params` 对有外层且非 static 的类型先取外层绑定。raw 时按可求得的擦除上界填入名称，否则把形参名与类型参数 zip。该映射本身无法表达上述全部键身份、显式空槽和形参重载与类型重载的恢复差异。`types/inference.rs::member_params` 另外处理捕获。下一层还要核对父类投影、声明作用域纠正和可赋值性。
