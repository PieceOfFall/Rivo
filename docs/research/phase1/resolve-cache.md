# Java 引用、表达式和常量的缓存语义

IU-263.8311.190。按 REA 清单核对 `intellij.platform.core.impl.jar`、`intellij.platform.core.jar`、`util-8.jar` 和 Java PSI 类。下列偏移按各自 JVM 方法计。上游包括[Java 高亮](java-dispatch.md)、[文件引用登记](unused-imports.md)、[符号定位](symbol-entry.md)和[调用搜索](calls-java.md)中实际进入 Java PSI 引用解析的分支。不同入口有各自选根和选候选的逻辑。

## 到达 ResolveCache 的条件

`PsiReferenceExpressionImpl`、`PsiJavaCodeReferenceElementImpl`、`PsiMethodReferenceExpressionImpl` 的 `multiResolve` 各带自己的 resolver 进入 `PsiImplUtil.multiResolveImpl`。第一重载在 24 找文件节点，59 取对应 PSI 文件。缺 FileASTNode、缺 manager 或文件失效均有校验和日志，若校验未中断，相关分支返回空数组。

第二重载在 112 查方法引用的 `ThreadLocalTypes.hasBindingFor`。存在绑定时 122 直接执行当前 resolver。其余交第三重载，47 进入项目 `ResolveCache.resolveWithCaching`，要求防重入，保留 incompleteCode 和所在文件。另一路 `JavaResolveUtil.resolveWithContainingFile` 在 48 直接进入该缓存，59 将零项结果折到 Java 的空数组。[Java 错误访问器](java-dispatch.md)和 [LocalRefUseInfo](unused-imports.md) 的优化分支都向它传入已知文件。`advancedResolve` 的唯一项判定发生在数组返回之后，不能提前把多结果折成一次失败。

## 八个槽位

`ResolveCache.getIndex` 返回三个偏移之和。引用对象作为表内的键，resolver、调用工具名和文件路径没有另外拼进键。物理标志来自指定文件或相应重载的引用元素。`incompleteCode` 是解析调用参数，不能拿项目是否已建完索引替代。

| 物理属性 | 允许不完整代码 | 多结果 | 单结果 |
|---|---|---:|---:|
| 物理 | 是 | 0 | 1 |
| 物理 | 否 | 2 | 3 |
| 非物理 | 是 | 4 | 5 |
| 非物理 | 否 | 6 | 7 |

* 符号引用的集合重载固定用完整代码、多结果。带所在文件的上下文解析器和符号引用重载始终断言读权限，普通多结果及单结果重载按物理性断言。各自检查取消。
* `getMap` 延迟通过 AtomicReferenceArray 创建表。`ResolveCache$2` 基于 `com.intellij.util.containers.ConcurrentWeakKeySoftValueHashMap`，键弱引用，默认使用 canonical 哈希策略。表对象自身重写相等和哈希为对象身份，这影响下面的防重入键。一般值为软引用，空对象数组和内部空值标记为强引用。强值仍然不阻止弱键消失。
* `resolve` 偏移 29 调 get，非 null 才在 60 命中返回。`ResolveCache$2.put` 将 null 换成占位对象，get 在 18 比较、21 转回 null。因此单次计算得到 null 不会在下次命中，非 null 的空数组却能命中。多结果外层还会把底层 null 转为空数组，符号集合外层转为空列表。调用者看到同样的空结果，内部是否可复用仍可能不同。
* 未命中在 61 标记当前递归栈，计算后 113、132 或 151 校验单个解析结果、数组内的元素或直接返回的 PSI 对象。156 查询 `mayCacheNow`，允许才在 170 调 `cache`。后者 29 复读并发结果，引用相同直接返回，否则 56 交 `IdempotenceChecker.checkEquivalence` 再在 62 写入。没有按键独占整个计算。命中时的随机重算检查受 `isUnitTestMode && !isInStressTest` 等条件控制。
* `PsiManagerImpl.beforeChange` 同步发布 ANY_PSI_CHANGE_TOPIC。`clearArray` 在物理变更时清八个槽，非物理变更时从第 4 个下标清到末尾。低内存全清。`dropResolveCaches` 先处理文件队列再通知物理变更。清除是替换槽位，旧计算即使仍持有原表，也不能凭旧表写入之后新建的表。

## 防重入和中间值

`ResolveCache.resolve` 在 79 生成引用和本次缓存表的 Pair，85 调 `RecursionManager.doPreventingRecursion`，开启中间值记忆。未要求防重入则 93 直接算，但外围仍查栈标记。

1. `RecursionManager` 以计算对象的类名创建 guard，按线程维护 CalculationStack。MyKey 含 guard ID 和用户键，缓存哈希。查询时允许比较相等的用户键，已压栈的两个键都禁止深比较时只认同一个用户对象。不同缓存分区中的同一引用不能仅按引用名判环。
2. `RecursionManager$1.computePreventingRecursion` 在 46 先查重入。再次遇到栈内键就调用 `prohibitResultCaching`，在普通模式下返回 null。开启防递归断言时会抛异常。未重入且开启中间记忆时，命中的中间值在返回前对其依赖的每个防重入键再次标记禁止缓存。
3. 真正计算在 234 压入帧，250 调计算器。有内部防重入依赖的帧可在 280 连同依赖一起临时记忆。正常和异常返回均在 295、335 清理栈。中间表采用软键软值，生存期受最外层循环起点约束。
4. `CalculationStack.prohibitResultCaching` 递增重入计数，定位循环起点。只更新起点之后各帧的恢复值并记录它们所依赖的起点。发现更外层的循环时清空中间表。`afterComputation` 弹栈并在深度退出最外循环后清中间表，在 265 至 268 恢复该帧的计数。`markStack` 所得的 `mayCacheNow` 比较进入时和当前计数。
5. 以单线程 A 调 B，B 再调 A 为例。若无其他递归，内层 A 被阻断，B 的恢复值已更新，B 在返回时不能向普通表发布依赖此次阻断的计算。最外 A 退出时恢复进入前的计数，允许缓存其最终结果。不能把一次重入等同于永久缓存空值，也不能全局禁用之后的复用。

## 表达式类型和临时绑定

`JavaResolveCache.getType` 在 16 问 `MethodCandidateInfo.isOverloadCheck`，其依据是当前线程的 overload.guard 是否非空。同时在 23 判定为 poly expression 才在 41 直接执行函数，其余在 57 使用 `CachedValuesManager.getProjectPsiDependentCache`。方法名引用的 `getType` 若父级是方法调用，直接委托父级。`PsiMethodCallExpressionImpl.getType` 自己在 11 进入 JavaResolveCache。

* `PsiPolyExpressionUtil.isPolyExpression` 对函数式表达式为真，括号向下递归。有菱形的 new、非布尔非数值条件表达式和 switch 表达式要看赋值或调用上下文。方法调用还要求没有显式类型实参，并且方法未解析，或者返回类型涉及该方法自身的类型参数。具体上下文包括表达式列表、数组初始化、部分条件表达式、返回、普通赋值、非 var 变量、lambda 与符合条件的 switch 结果。会跳过外层括号。
* `MethodCandidateInfo.computeWithKnownTargetType` 对参数去括号后只留下 poly expression，按当前方法、形参位置、可变参数模式和替换计算目标类型，写入 `ThreadLocalTypes`。非调用父级或 `PsiResolveHelperImpl.hasOverloads` 判定有重载时禁止依赖该绑定的结果进入长期缓存。后者用无冲突裁决器且接受 varargs 的 MethodCandidatesProcessor，分别遍历方法名或 new 的类引用，判断候选数是否大于 1。
* `ThreadLocalTypes.hasBindingFor` 从内向外查 `containsKey`，`getElementType` 查非空类型，因此强制绑定 null 也能让方法引用绕开公共缓存。命中的这一层若要求禁存，会对其 guard 调 `prohibitResultCaching`。`InferenceSession` 也在临时绑定内推断，finally 清掉临时引用，并把适用性错误或擦除标记交还候选。

## CachedValue 和常量不共用一套空值规则

`CachedValuesManager.getProjectPsiDependentCache` 用 provider 的类名在全局表中找 Key，实际数据放在 PSI 上下文对象的 user data。UserDataHolderEx 在创建时通过 putUserDataIfAbsent 竞争，其他持有者同步创建。`PsiCachedValuesFactory` 默认对非 StubBasedPsiElement 且非 PsiFile 的 PSI 持有者优先直接引用，可通过 `ide.prefer.hard.refs.psi.cached.value=false` 关闭。其余用软引用。普通 provider 的静态入口还会给非物理元素追加所在文件依赖，`getProjectPsiDependentCache` 的包装器对物理对象依赖全局 PSI 修改计数，对有文件的非物理对象额外依赖文件。

`CachedValueBase.getValueWithLock` 先检查有效数据。35 标记栈，52 以当前缓存对象防重入。若保护结果为 null，65 直接计算并跳过该次发布。正常时 78 检查标记，若允许缓存，再取最新数据并判断能否复用，152 以预期旧对象同步比较后发布，竞争失败则重试。数据对象存在且其 value 为空仍可命中。依赖为嵌套缓存时询问是否有效，否则负时间戳或戳不等即失效。`PsiCachedValue` 对失效 PSI 返回负戳，对目录用全局计数，普通 PSI 用所在文件的修改戳。可被全局计数涵盖的依赖有快速路径，计数失配仍会回到逐项检查。`PsiModificationTrackerImpl` 在进入与退出索引模式都递增计数，普通事件排除属性变更前和仅改变可写属性的情形。

`JavaResolveCache.computeConstantValueWithCaching` 则按变量是否物理分别使用弱键表。73 查表，82 对内部 NULL 单独判断并直接返回空值，未命中才在 101 计算，124 写入值或 NULL。物理改变清两张，非物理改变只清非物理表。

## Rust 对照

`76d1a4b` 的 `crates/java/src/resolve/mod.rs` 中 `ResolutionCache` 属于 Snapshot，`Resolver::resolve` 另有按 RefId 的局部 memo 与 active。深度达到 32 或再次插入同一活动引用时返回默认值，退出后局部表少于 65,536 项就记住本层结果。未在此处看到上述按循环起点传播禁存状态的逻辑。`references.rs` 的 `common_bindings` 针对同名引用批量保留定义、恢复目标、歧义，限额为 128 个名字、65,536 个引用及 32,768 个歧义项。后续移植需分开看上下文、递归和修订版本，不能把共享缓存命中率当作解析结果等价的证据。
