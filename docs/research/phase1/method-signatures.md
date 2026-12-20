# 方法签名、覆写等价与子签名

IU-263.8311.190。适用于[方法筛选](overload-order.md)、[函数式接口](lambda-interface.md)及[调用的父方法](calls-java.md)。指令偏移对应所在方法。

## 签名的实际参数

* `MethodSignatureBackedByPsiMethod.create` 默认用 `PsiUtil.isRawSubstitutor` 判断。raw 时 40 为方法形参补 raw 替换，方法形参列表改为空。51 验证替换器，取消原样抛出，其他异常包装为方法实现类对应的 PluginException。raw 实参在 137 替换、142 擦除，再交给构造器。非 raw 直接用声明类型。
* `MethodSignatureBase` 两个构造入口都把 ellipsis 先转数组，再逐个应用替换器。数组入口还拒绝无效的替换器。擦除数组惰性保存，签名哈希以 0 表示尚需计算。`MethodSignatureHandMade` 用传入的名称和构造器位，自己的方法形参有任一替换为 null 就算 raw。
* `HierarchicalMethodSignature` 构造器 18 取 raw 标志，22、25 重新从方法读参数，辅助方法 31 逐个取 `PsiParameter.getType`，再经过基类替换。这意味着普通 raw 签名预先擦除过的数组并没有作为这里的输入。`MethodSignatureBackedByPsiMethod.equals` 遇同一方法对象直接为真，其他交给基类比较。

## 擦除与散列

`TypeConversionUtil.erasure` 保留 Java null。内部访问器 `$3` 保留 primitive 和普通通配，捕获沿上界递归。数组递归组件且不变时复用，交集沿 `PsiTypeVisitor.visitIntersectionType` 的 13、14 只进首项。析取经 `PsiTypesUtil.getLowestUpperBoundClassType`，取 LUB 类或其交集中首个能解析的非接口类，找不到就保留原析取。

类引用解析到非 fresh 的形参时，`typeParameterErasure` 取 extends 声明的第一个引用类型。若该界本身是形参，先查预替换器是否有该键，有则替换后用单参 erasure，无则带 visited 递归。循环、缺界或未解析用形参作用域的 Object。能解析到普通类的首界由工厂按声明建类型。访问器处理其余类引用时 43 直接 `rawType`。

`MethodSignatureUtil.calcErasedSignatureHashCode` 从方法名哈希开始，用 31 累入参数个数和前三个位置中非空类型的哈希。任一方法形参有多重 extends 界，17 改用规范化擦除。`canonicalErasure` 递归数组组件，直接引用本方法的多界形参时，140 擦除每一界，169 按 canonical text 选择字典序最小的非空结果。实际 `calcErasedParameterTypes` 仍逐项普通擦除，不能用该哈希规则改变参数。

## 各比较入口

1. `areSignaturesEqualLightweight` 比较是否构造器，除均为构造器且至少一项是层级签名外还在 77 比名字。参数个数相同，逐位置 primitive 属性一致，primitive 在 164 还要求类型相等。
2. `areErasedParametersEqual` 在 28 比擦除数组。不同则 38 检查是否仅形参边界顺序不同，46 再要求完整签名相等。前者要求两边有相同的非零方法形参数量，每个不同位置直接解析到同序号的形参，207 要求 extends 长度相同且大于 1、转为集合后相等。擦除策略的 equals 先过轻量条件再比擦除参数。`areOverrideEquivalent` 自己仅检查方法形参数目相同或一侧为零，再在 63 比擦除参数。
3. `getSuperMethodSignatureSubstitutor(M,S)` 要求方法形参数量相同。从 S 的替换器开始把每个 S 形参映到对应 M 形参。181 以 M 的替换器取 M 的各上界，246、251 对 S 上界先用刚得的映射再用 M 的替换器。287、312 各自移除 Object，322 逐形参要求两个集合相同，失败返回 null。
4. `areSignaturesEqual` 先判对象身份并经过轻量检查，39、42 正向尝试统一和内部比较，失败再于 52、55 反向试。`checkSignaturesEqualInner` 拒绝空统一器。擦除数组需相同或通过前述边界重排判断，然后在 90、103 用同一统一器逐对替换、比较参数。
5. `isSubsignature(S,M)` 轻量判断后仅在 37 构造 M 对 S 的统一器。44 完整比较不通过，且 M 还声明方法形参就失败。M 无方法形参才逐个用 M 参数对照 106 经 S 替换器擦除的 S 参数。`isSuperMethod` 另排除 private、缺类、同一类对象和不同包的包可见父方法，96 要求可投影，133 才比子签名。
6. `isReturnTypeSubstitutable(d1,d2,r1,r2)` 对 void 要求对方也是 void，对 primitive 要求相等。r1 为类或数组且 r2 存在时，在 51 取 d2 对 d1 的统一器。70 若 r2 可接受适配后的 r1 则成功。签名不等时 88 比 r1 和擦除后的 r2，其余比较原返回类型。

`findMethodBySignature` 与 `findMethodBySuperSignature` 都在构造器情况下改用目标类名，按同名方法和替换器的返回顺序查找，前者 124 用 equals，后者 124 用子签名。`findMethodBySuperMethod` 还要把父声明定位到候选类的类型视图。`doFindMethodInSuperClassBySignatureInDerived` 先限定直接声明，checkDeep 时沿单个 getSuperClass 继续。

## Rust 对照

`crates/java/src/resolve/signatures.rs` 的 `Signature::new` 对 raw 层级保留固定实参，`equivalent_bounds` 去掉 Object 的影响，`same_as` 与 `sub_of` 分开子签名及擦除路径。`types.rs::erased_variable` 提供声明处擦除。仍需核对每个消费者实际取用的签名种类、统一方向、参数键身份和返回类型竞争。
