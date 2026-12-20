# Java 重载消解怎样修改候选序列

IU-263.8311.190。`JavaMethodsConflictResolver`，普通调用和构造器共用。输入为[候选处理器](method-candidates.md)的原列表。`resolveConflict` 在实参是表达式列表且列表已在重载栈时记录递归错误，源码接着调用 `guardedOverloadResolution`。日志实现可能中断执行，此处没有另一个兜底选择器。

## 主干

下表是 `guardedOverloadResolution` 内部的指令偏移。每次筛选后若长度为 1 都直接返回，不保证可访问、静态正确或适用。调用方还可分别询问这些标志。

| 偏移 | 条件及作用 |
|---|---|
| 9–39 | 空给 null，单项原样返回 |
| 42 | 去掉特定的接口静态方法 |
| 71、83 | 建按候选惰性取 getSubstitutor(false) 的 FactoryMap，第一次按参数数目检查，保存布尔值 atLeastOneMatch |
| 111、136 | 处理同签名和父方法，之后比较访问等级 |
| 168 | 第二次按参数数目检查，**不覆盖**第一次的布尔值 |
| 198 | 第一次返回真才筛潜在兼容性 |
| 225、250、256 | 筛适用等级。唯一先返回，仍不唯一且首次返回假才返回 null |
| 263 | 以得到的最大适用等级、offset 0 两两比较更具体方法 |
| 293 | SDK 早于 7 的空变长尾部兼容分支 |
| 329–355 | 剩余候选放 HashSet。唯一等价类则返回其中一项，其他给 null。上游仍持有被修改的列表 |

## 逐步筛选

### 限定和参数计数

1. `checkStaticMethodsOfInterfaces` 只对表达式列表生效。方法为 static、来源不是静态导入、声明在接口内，才取限定类。父为方法调用时先尝试限定引用解析成类。没有限定时可用作为 resolveScope 的类。有表达式但未直接解析成类则从类型取类。只有非空且和声明接口不等价才移除。
2. 实参数量优先用预计算类型数组长度，否则取表达式个数。`checkParametersNumber` 两轮均逐个查取消。首轮 52 遇静态上下文不正确，59 **立即返回 true**，不回滚已作的修改。因此 atLeastOneMatch 也可代表这一提前退出。
3. 语言至少 8 在 113 看候选副本的 isVarargs，低版本 124 看方法声明的 isVarArgs。允许变长且实参数至少为形参数减一，或个数完全相同，即匹配。首项匹配前，错配位置只记入 IntList。首个匹配出现时倒序移除先前错配，以后错配就地移除，修正循环下标。所有项都错配时列表仍在，返回 false。
4. 首轮清理**之前积累**的错配且当前匹配为变长时有例外。不同方法经 map 取各自替换，271 调 `MethodSignatureUtil.isSubsignature(待删者签名, 当前者签名)`。成立就保留该旧项。之后遇到的错配和第二轮都没有这个例外。

### 同签名与访问等级

* `filterSupers` 先取包含文件的 resolveScope，对所有候选方法在 134 取层次签名的父签名。非接口的全部加入父方法集，接口的只加有声明类且非 `java.lang.Object` 的项。再按原序扫描，非 static 且在父方法集内的 305 移除。
* 对剩余项按替换后的方法签名维护代表。首次 371 记入。新项在接口、旧项在 Object 时 440 **只换 map 中代表**。新项在 Object、旧项在接口才 478 从列表按对象移除新项。同一方法对象、两个来源都是类且新来源严格包含旧来源、旧项不可访问时 551 也只换 map 代表。不会把整个签名 map 重建成一份去重列表。
* `checkAccessStaticLevels` 先记全部等级并求最大值，后倒序移除更低者。`getCheckAccessLevel` 10 只读 isAccessible，真 1 假 0。全不可访问时没有更低者。不要将此步和第一轮参数数目中的 isStaticsScopeCorrect 合并。

### 兼容性、适用性与具体性

* `checkPotentiallyCompatibleMethods` 53 取三态，NO 在 67 立即移除。UNSURE 另存，剩余总数大于不确定项数才 111 对不确定集合 removeAll。全不确定时保留，全 NO 时可以为空。
* `checkApplicability` 对每项查取消并在 54 取 pertinent applicability。累计最大值从零开始，已有正等级且出现不同等级时标记需要过滤。仅有差异才在 129 重取等级，142 移除低于最大者。等级 1 是不适用，2 为变长，3 为固定。全为 1 也能留下多候选。
* `checkSpecifics` 对等级 1 不处理。从索引 i=1 起比较每个 j<i，每对查取消。先调用 nonComparable，传 fixedArity 为等级是否 3，普通实现恒 false，方法引用会覆盖。107 将较后 i 作 FIRST、较前 j 作 SECOND。FIRST 赢则 143 删 j、递减 j 和 i，继续内层。SECOND 赢则 161 删 i、递减 i，转下个外层。NEITHER 不删。该过程按已有次序就地处理。
* `checkPrimitiveVarargs` 仅 JavaVersionService 判断未达到 SDK 7 时运行。找参数数目减一等于实参个数、末尾变长组件为 Object 的最后候选。若另一个不同的方法在相同条件下末尾为原始类型变长，则删所记 Object 候选一次。
* `CandidateInfo.equals` 要求运行时类相同，包前缀标志、静态问题、访问类、可访问性、候选元素、当前文件上下文、place 和原替换均相等。MethodCandidateInfo 还比较 isVarargs，hashCode 也加此位。由此最后的 HashSet 和按替换方法签名的 map 解决不同问题。

`76d1a4b` 的 `crates/java/src/resolve/specificity.rs::choose` 在选择集合中单项先返回，遇不确定标志可返回歧义，Java 路径按最早调用 phase 缩减，再看形参和继承，对候选数乘参数数有 8192 的防护。`recovery.rs` 另处理失败调用。与上表对齐要追问进入 choose 前还剩哪些方法、固定和变长副本是否已合并、失败方法是否还参与导航。本文未据此推断任何请求输出。
