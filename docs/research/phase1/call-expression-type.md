# 方法调用表达式的返回类型

IU-263.8311.190。`PsiMethodCallExpressionImpl.getType`、`resolveMethod`、`resolveMethodGenerics` 三个入口分别取类型、解析单个方法、做 `advancedResolve(false)`。以下为类型入口在本构建的指令路径。参见[引用解析](reference-resolution.md)、[最小上界](generic-lub.md)和[替换器](type-substitution.md)。

## 类型缓存与重载保护

`JavaResolveCache.getType` 在 16、23 同时满足正在重载检查、当前表达式为 poly 时直接运行求值函数。其他在 57 调 `CachedValuesManager.getProjectPsiDependentCache`。后者由 provider 实现类全名从全局表取 Key，在表达式 user data 上查参数化缓存，以当前表达式作参数。`PsiDependentHandlerProvider.compute` 依赖 MODIFICATION_COUNT。非物理元素且有文件时另加该文件。计算出的 null 也包在 Result 中。

`doWePerformGenericMethodOverloadResolutionNow` 另有判断。语言级别至少 8，且向上略过括号后不是非 poly 的条件表达式，才向父层找参数表，遇 PsiReferenceExpression 停止。71 要求该参数表正在重载检查，且表中没有任何去括号后已有 ThreadLocalTypes 绑定的表达式。若成立且当前候选方法使调用本身为 poly，TypeEvaluator 记录错误日志。它与前面的缓存绕行条件不同。

同一服务还在 `computeConstantValueWithCaching` 用变量为键，分物理与非物理并发弱键表，空结果以独立哨兵保存。`beforePsiChanged` 在物理变更时同时清两表，非物理变更仅清非物理表。调用的类型缓存没有使用这两个变量表。

## 求出类型不要求唯一方法

`TypeEvaluator.fun` 在 20 对方法引用用所在文件、incomplete=false 和 `PsiReferenceExpressionImpl.OurGenericsResolver` 做 multiResolve。按结果数组原顺序，在 130 计算每项的类型。任一缺失则 141 返回 null。首项作为累积类型。158 与后续项相等则保留原累积对象，不另合并空性。不同则 **164 先装入新项，166 再装入累积项，174 调用 LUB(新项,累积项)**。合并失败在 185 返回 null。

结果为空时累积值保持 null。200 在文件 resolve scope 进行[类类型纠正](supertype-projection.md)，仍为空即返回 null，非空才 217 经 JavaExpressionTypeNullabilityPatcher。此循环中没有另做唯一性或 isValidResult 筛选。

`getResultType` 在 58 对无元素结果返回 null。校验方法，91 先试 getClass 特例。普通路径 119 拒绝无声明返回类型，校验并把类返回类型调到调用方语言级别。低于 5 用原返回擦除，其余走捕获。

`PsiTypesUtil.patchMethodGetClassReturnType` 要求泛型可用、方法名 getClass 且声明类为 java.lang.Object。有显式接收者取其类型的擦除。否则沿上下文找到 CLASS 或 ANONYMOUS_CLASS 元素并按该类构造类型。nullType 会记错误。`createJavaLangClassType` 在引用作用域查 java.lang.Class，要求只有一个直接形参，绑定为 extends 接收者类型，按当前位置语言级别构造并捕获顶层通配。缺接收者类型或缺合适的 Class 时返回 null，外层继续普通路径。方法引用重载另取 `PsiMethodReferenceUtil.getQualifierType`。

## captureReturnType 的顺序

1. 校验候选替换器。替换结果缺失时 31 擦除原返回。方法候选已标 erased 时 54 擦除替换后的返回。
2. 泛型方法且语言低于 8 或有显式类型实参时检查 raw 转换，其中语言和显式参数两个条件都以泛型方法为前提。非泛型方法则以文件 SDK 至少 8 为条件。113 先求擦除，只有擦除与替换结果不同、属于 MethodCandidateInfo 且 139 适用时才遍历实参。
3. 以 applicability level 为 2 判断变长形式。208 的 `PsiTypesUtil.getParameterType` 对超出位置复用末形参，ellipsis 在变长时取组件，固定时转数组。替换后的形参和实参类型均存在，且 239 判断是 raw 到泛型的转换，247 返回擦除。
4. 257 若相对方法是 raw 替换，264、271 比较原返回和替换后返回的擦除。相等在 284 用原返回的擦除。余下 288 在调用位置[捕获顶层通配符](wildcard-capture.md)。

`JavaGenericsUtil.isRawToGeneric(L,R)` 对 primitive、相等和只有一侧为数组返回 false。双数组递归组件，先 R 后 L 的交集逐项任一成立即可。R 捕获看上界，R 匿名类看基类。两个类均须解析。L 为形参而 R 不继承也不等于它时通过。声明不等价时 353 或 384 将子方替换器投影至父方，无继承关系则 false。按 L 的形参迭代，R 提早耗尽就 false。L 普通替换，R 在 473 用 bounds promotion。L 实参存在而 R 缺失时，除 L 为无界问号外都返回 true。两者都有而 526 的 `typesAgree(L实参,R实参,true,R形参,R替换器)` 不成立也返回 true。走完整个循环为 false。

## Rust 对照

`crates/java/src/resolve/specificity.rs::ambiguous` 对 Java 调用以及 `recovery.rs` 的恢复结果都可走 `types/lub.rs::call_result`。当前 Rust 折叠在不相等时调 `join.lub(&acc,value)`，实参位置与上述 164、166 逆序。共同父类遍历、空性和实例身份是否因此可观察，需要按实际消费者验证。尚未改动实现。
