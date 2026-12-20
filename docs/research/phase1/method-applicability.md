# 从调用现场取得替换与适用等级

IU-263.8311.190。[重载处理](overload-order.md) 调 `MethodCandidateInfo` 的多个不同接口。以下数字对应 JVM 方法内部指令，区分用于选择的等级、最终有效性与类型推断错误。

## 兼容性是三态

`isPotentiallyCompatible` 对非表达式列表直接 YES。否则先看形参和表达式。

* 语言至少 8 且候选不是变长形式，个数必须相同。其他情况实参数不可少于形参数减一，零形参不能有实参。按实参下标取形参，越界复用最后一个。仅变长副本把 PsiEllipsisType 换为组件。190 前用 getSiteSubstitutor 替换形参类型。
* `isPotentialCompatible` 遇到函数式表达式，目标如果是当前方法自身的类型参数，直接 YES。否则必须找到函数式接口方法，lambda 参数数也必须一致，不满足为 NO。表达式自己的 isPotentiallyCompatible 为 false 只给 UNSURE。括号向内递归，条件两臂及 switch 各结果按 NO 优先、UNSURE 次之合并。其余表达式在此处 YES。
* 任一 NO 即停。只要还有 UNSURE 先返回 UNSURE。只有全部通过才检查方法有类型形参且显式类型实参不为 null 时数量是否一致。这项失败是 NO。上层列表过滤和推断时对 UNSURE 的处理不同。

## 两个独立等级

`getApplicabilityLevel` 和 `getPertinentApplicabilityLevel` 各有一个以 0 表示未算的字段。1 不适用，2 变长，3 固定。`isApplicable` 用后者不为 1。`isValidResult` 还要继承的可访问和静态正确。

1. 普通等级缺实参类型给 1，否则使用包含返回约束的 getSubstitutor 和 `PsiUtil.getApplicabilityLevel`。成功后若类型实参上界不成立则回到 1。
2. pertinent 计算在无实参列表或语言低于 8 时复用普通等级。其余用本轮 FactoryMap 或 getSubstitutor(false)。若方法有类型参数、没有显式类型实参且不是原始类型调用，先触发取替换。无 applicabilityError 且 52 的潜在兼容为 YES，64 按候选副本给 2 或 3，其他给 1。
3. 其余候选先取替换，用实参列表作键在 106 做重载递归保护，返回 null 给 1。在临时目标类型下取实参类型，缺失给 1。调用底层等级检查，允许 unchecked 和 varargs。检查器对 PsiLambdaExpressionType 或 PsiMethodReferenceType 取表达式，要求目标非数组且 `fun.isAcceptable(left,method)`。其他走 `TypeConversionUtil.isAssignable(left,right,allowUnchecked)`。固定副本将小于 3 的等级转为 1，变长副本可以保留 3。141 再校验类型实参。
4. `isTypeArgumentsApplicable` 对显式数量不等且声明方法语言低于 7 的特殊路径只接受声明形参数为零且 SDK 至少 7。其余问 `GenericsUtil.findTypeParameterWithBoundError`。逐个取替换，缺替换无错误。有上下文先 captureToplevelWildcards，仍为 super 通配符时跳过。代入各 extends 类型，非空且不能从实参赋值即返回首个错误上界。默认允许 unchecked。

## PsiUtil.getApplicabilityLevel

* 实参数少于形参数减一，直接 1。raw 检查要求有声明类且方法和类两者的 `isRawSubstitutor` 都成立。后者先看 hasRawSubstitution，再在 typeParametersIterable 找替换为 null 的参数。
* 119 先验证最后一个形参之前的所有位置。实参类型为空失败。形参若为类类型先设语言级别再代入替换。普通情况直接问检查器。raw 情况只在擦除非空且检查失败时拒绝。
* 数量相等时零个直接 3。最后一项实参类型为空直接 1，186 先试原替换，成功为 3。raw 再于 203、226 试非空擦除，成功也为 3。
* 否则须允许变长、242 方法为 varargs 且语言至少 5。少一个实参时 268 给 2。尾项有实参时还要求末形参本身为变长且替换后为数组。组件若为捕获且其上下文 SDK 早于 8，退到原通配符。类组件设调用语言级别。从最后的形参位置验证余下每一个实参，缺类型或 428 检查失败给 1，全部通过 444 给 2。没有进入变长路径给 1。

## 目标类型的动态作用域

`computeWithKnownTargetType` 仅对表达式列表建立绑定。缓存父节点是否禁止复用结果，依赖 PSI 全局修改计数。父节点不是调用或 `hasOverloads` 为真即禁止。表达式去括号后只留非空且是 poly expression 的项。103 进入 `ThreadLocalTypes.performWithTypes`，内部 lambda 在 50、53 为每项计算并写入目标类型。

`PsiTypesUtil.getTypeByMethod` 这里 inferParent 为 false。非方法、零参数、普通方法个数不等或向外跳过括号仍找不到实参下标给 null。越界复用末形参，省略号类型按候选形式换组件或数组，再代入替换。方法为 raw 时取擦除。ThreadLocalTypes 在递归保护栈从内向外找。getElementType 只认非空，hasBindingFor 只看 containsKey。查到且相应上下文禁止缓存才调用 prohibitResultCaching。嵌套候选不能共享一张全局目标表。

## 现场替换和推断替换

* `getSubstitutorFromQualifier` 只取基类保存的原替换。`getSiteSubstitutor` 在其上按两个数组较短的长度放入显式实参。`getSubstitutor()` 等同 true。布尔重载在字段为空、语言至少 8 且不带返回约束、或者处于任意重载检查时重新进入计算。
* `isRawSubstitution` 只对非 static、存在声明类且限定符对它为 raw 成立。显式实参数组非 null 时，raw 直接建原始替换返回，其他逐项放入并在 248 写字段。这里空数组与 null 必须分开。
* 显式数组为 null，先标记递归栈，60 走 DefaultParameterTypeInferencePolicy。65、82、98、120 分别排除正在重载检查、语言至少 8 且不带返回约束、图推断栈包含实参表父节点、stackStamp 不允许缓存。任一成立直接交临时值，全部允许才 145 写入字段。
* `inferTypeArguments` 默认从表达式列表取实参，非列表用空数组。排除返回约束时，无列表直接 EMPTY，否则 55 以列表作保护键且 61 要求结果非 null。带返回约束时直接计算。计算体遇 raw 建原始替换，缺父给 EMPTY，其余把方法类型参数、形参、实参、当前候选、父、策略和语言传 `PsiResolveHelperImpl`。后者补 getSiteSubstitutor，再按语言是否至少 8 分 PsiGraphInferenceHelper 和 PsiOldInferenceHelper。
* `setApplicabilityError` 在不处于重载检查时保存 inferenceError 文本。若有实参列表，只有该列表正在重载栈才 47 标记 applicabilityError。若没有列表，有任意重载检查才标记。`getInferenceErrorMessage` 先触发 getSubstitutor，AssumeAlreadyComputed 版本直接读。错误文本与适用性失败位不能相互替代。

`76d1a4b` 的 `crates/java/src/resolve/applicability.rs` 中 `bind_explicit` 对空实参或空声明名表直接 Some(false)，数量不等返回 None。`applicable_with_bindings` 数量一致先尝试固定，成功即返回，失败后才按末尾省略号尝试展开。`try_invocation` 在 primitive 类别变化时提升到 Loose。IDEA 的两种候选可在同一轮共存，装箱会在更具体比较中再读。以上只是代码对应，尚需接入约束生成、求解与具体性判定的实现证据。
