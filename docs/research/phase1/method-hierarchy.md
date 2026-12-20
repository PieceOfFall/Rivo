# 可见签名和直接父方法是怎样合并的

IU-263.8311.190。`PsiSuperMethodImplUtil` 使用[父类投影](supertype-projection.md)、[签名判等](method-signatures.md)和声明可见性。指令偏移均按方法起点计算。

## 缓存和构造参数

* `getVisibleSignatures` 取类上的 SIGNATURES_FOR_CLASS，使用类自身作用域和空名称提示，返回结果表的 values。
* `getSignaturesByName` 取类上的 SIGNATURES_BY_NAME，按名称与 GlobalSearchScope 组成的 Pair 惰性建表。两者起始替换器都是 EMPTY，包含 private，初始 visited 为空且 raw=false。
* `getHierarchicalMethodSignature` 另在方法上按作用域建表。若有所属类，从按名表用方法的 EMPTY 签名查找。缺失时在 `lambda$getHierarchicalMethodSignature$1` 的 62 只包装本方法。三处均依赖 PSI 的 MODIFICATION_COUNT。
* `processDirectSuperMethodsSmart` 没有所属类或不允许有父方法即返回 false。其余直接查按名表，缺失则无回调并返回 true。存在时依次交付可访问的直接父方法，消费者 false 终止。

## 同时使用的三份表

`buildMethodHierarchy` 在 28 检查取消。每层有两份有序表和一份局部的同擦除分组。

| 数据 | 键相等判断 |
|---|---|
| result，最终返回 | 签名 equals 成立之后，任一 static 即通过，或按给定方向的返回类型可替代。否则要求两方所属类都存在且至少一个为注解类型 |
| sameParameterErasureMethods，当前声明 | 使用 MethodSignatureUtil 的擦除策略，值为当前类中同擦除的方法列表 |
| map，正在合并的层级 | 先过 `areSignaturesErasureEqual`。本层同擦除分组缺失或至多一个方法时直接相等。多个方法时，双方返回都缺失通过，仅一个缺失失败，其他各自替换再擦除后比较 |

没有提示时取本类 getMethods，有提示时取 findMethodsByName(name,false)。121 校验有效性，过滤被禁止的 private。150 为键创建 EMPTY 签名，164 为层级值使用现场替换器，两次均传当前 raw 标志。先把方法追加进同擦除列表再于 255、267 写入 result 和 map，局部冲突检查因此能看到刚加入的声明。

282 遍历[按作用域纠正并捕获的直接父类](supertype-projection.md)。跳过无声明和当前路径已有项。366 调 `PsiSuperMethodUtil.obtainFinalSubstitutor`。raw 上下文时先用父替换器已有的键在派生替换器上建 raw 映射，随后 113、123 对每个父形参依次施加父替换和派生替换。向上传递的 raw 位要求当前 raw 或父替换器为 raw，并且父类本身有直接形参。416 递归时关闭 private，保持原名称、作用域。425 回到本层后移除该父类，其他继承路径仍可再访问它。

503 根据返回层级的实际方法、替换器和 raw 标志重建键。若层级值的可访问父边中有两端类存在且本方法所属类并不继承对端的边，592 之后先收集当前键和该父边。627 逐项处理正常值，完成这一父类的结果后再于 685 处理收集的边。所有直接父类处理完，758、789 从 map 补入 result 尚未包含的键，不覆盖已有值。

## putInMap 的方向

继承自别的接口的 static 方法直接略过。58 找不到现值则 74 复制并在 101 存入。设新到的层级为 N，旧值为 E，`solveMergeSuperType(C,M,S)` 表示是否能把 S 纳入 M 的父边，C 为当前类。

1. 112 先求 (C,N,E)。结果为 FORCE_MERGE，或为 MERGE_SUPER 且 120 判 N 的返回更具体，则 143 复制 N，152 并入 E，177 用新结果替换 map 中的值。
2. 否则 188 再求 (C,E,N)。若允许普通或强制合并则 212 把 N 加入 E。仍不合并才在 result 不含该键时于 247 单独保留 N。
3. `isReturnTypeIsMoreSpecificThan` 先各自替换返回类型。N 是 E 的子签名且有统一器时再适配双方，要求两个返回非空、有效、不等，且 E 的返回能在不允许 unchecked 的条件下接受 N 的返回。

`solveMergeSuperType` 要求 S 非构造器，S 的类 P 有值且不等于 C，并在 77 确认 M 是 S 的子签名。设 M 的类为 D。

* P 为接口或 Object，且 S 是 default、M 是 static、D 不继承也不等于 P 时，148 强制合并。两方法都非 default 时 239 普通合并。其他情况仅在两方法 equals 或 P 不继承也不等于 D 时普通合并。
* P 为其他类时，D 缺失或 D 是接口即不合并。只有 C 不是接口且 P 不继承也不等于 D 时在 300 普通合并。

`mergeSupers` 先查现值的可访问直接父边中有无同一方法对象。有则把新入项的父边递归并到那条边后返回。现值自身是同一方法对象，只补尚未包含的父边，其他则复制整条新边。`copy` 只递归读取 getSuperSignatures。每次 `HierarchicalMethodSignatureImpl.addSuperSignature` 都在 27 以本方法为位置做 `PsiUtil.isAccessible`，56 或 88 分别写入可访问与不可访问列表。

## 函数式接口消费者与 Rust

`PsiSuperMethodUtil.collectOverrideEquivalents` 在 77 排除被其他直接父类继承的项。105 投影剩余项，112 读其可见签名，164 排除本类已经声明的签名。193 按范围纠正方法所属类，211 重新找直接声明，投影成功后 255 合成替换，265 强制以非 raw 建签名，278、292 放入按擦除分组的 LinkedHashSet。与[函数式接口选择](lambda-interface.md)相接。

`crates/java/src/resolve/super_methods.rs::matching_super` 和 `has_sibling_super`、`signatures.rs`、`dispatch/incoming.rs::first_signature` 分别处理存在性、同级接口、签名和接收方。复核这些消费者需要分别保留键、层级值、合并候选和不可访问边。不能由存在某个同名祖先推断所有层级结果。
