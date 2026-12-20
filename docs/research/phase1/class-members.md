# 类作用域产生哪些成员

IU-263.8311.190。`PsiClassImpl.processDeclarations` 在本类语言级别下，带空 visited 和初始 raw=false 进入 `PsiClassImplUtil.processDeclarationsInClass`。下面追到类自身、祖先、源声明和扩展提供器。它给[变量冲突](lexical-scope.md)、[类名冲突](import-scope.md)及方法处理器供应候选。数字均为对应 Java 方法内的字节码偏移。

## 同一类在不同地方有不同的祖先

外层重载在 61 取 `place.getResolveScope()`。内层若来自类型参数列表、本类自己的修饰符列表或已经访问的类，直接放行。122 将先前 raw 位与 `PsiUtil.isRawSubstitutor(aClass, state 中的替换)` 合并。`NameHint` 从当前状态给出非空名字才在 191 转 `processCachedMembersByName`，否则 209 转 `processClassMembersWithAllNames`。

`getMap(aClass, scope)` 先按类做 `CachedValuesManager.getProjectPsiDependentCache`，内层 `ConcurrentFactoryMap` 以搜索范围为键创建 `MemberCache`。无显式范围的重载用类自身的范围。不能只按完全限定名合并这些表。

* `MemberCache` 构造器在 26 读项目索引状态，41、48 调 `unique` 和 `withRoot`。`JBTreeTraverser` 的 `FilteredTraverserBase.Meta` 初态为先序深度优先，包含自己，每个节点依 `getSupers()` 的顺序展开，去重并将序列物化。闭包 `lambda$new$1` 在 2 调 `PsiSuperMethodUtil.correctClassByScope`。
* 该修正对无全名、非真实文件、隐式类文件、没有虚拟文件、既非源码也非库的类保留原对象。其他类按全名在传入范围查找。若原文件有所属模块且映射文件属于同一模块，保留原对象。其他情况返回重新找到的类，可能为 null。修正为空且构表时处于索引不可用状态，原类文件为无 package 语句的 Java 文件，才恢复原类。其余 null 被 `mapNotNull` 移除。
* `myAllMembers` 按成员种类延迟计算，按上述顺序展开每类的该类成员，过滤无效项。`calcMembersByName` 直接走已物化的类序列，在 63、112、124 分别以 `checkBases=false` 查方法、内部类或字段。方法每类可加多项，另外两种每类最多一项。若方法查找同时拿到了请求类与实际位置，183 另加 `PsiAugmentProvider.collectExtensionMethods`。不带位置的 `getAllMembers(type, name)` 没有这一步。
* `skipInvalid` 调 `PsiUtilCore.ensureValid`，取消异常重新抛出，其余异常记录后跳过。按名处理的外层还会再次检查成员，避免取出后失效。

## 按名处理的顺序与停止条件

依 `ElementClassHint` 依次考虑字段、类、方法。以下偏移属于 `processCachedMembersByName`。每个进入处理器的成员都伴随声明持有者事件。

| 类别 | 直接声明 | 继承或补充路径 |
|---|---|---|
| 字段 | 121 先 `findFieldByName(name, false)`。非空时走本类分支，有效才在 155 以原状态执行。 | 仅直接查找为空时在 179 取同名表。按声明类逐项替换，382 执行。无归属类的异常项另报告。 |
| 类型 | 来自本类内部且前一级为类时，449 先执行这个类，再处理本类类型参数。若来自引用列表，跳过内部类。否则 502 先查本类，536 执行。 | 直接查找为空时于 560 取得同名表，有声明类才在 667 带替换执行。 |
| 构造器 | 721 检查特定处理器的构造器标志。仅遍历本类构造器，783 执行，完成后直接返回。 | 不沿父类找同名构造器。 |
| 普通方法 | 813 直接取同名表。逐个检查取消，892、901 核对是否要求构造器。 | 有归属且该声明类未被 visited 排除才在 975 执行。整个列表处理通过后，若提供了 visited，1039 将列表中各成员的归属类加入。 |

直接声明的执行返回 false 可立即停止。来自同名表的循环把 false 记在局部标记上，继续处理当前列表，循环结束后才向上返回 false。因而保留同层冲突的机会。命中直接字段或内部类但有效性检查失败，不会改走“直接查找为空”的分支。

### 成员替换

静态成员沿用传入替换。实例成员按 `ScopedClassHierarchy.getHierarchy(aClass, resolveScope)` 取声明类在该语言级别的 `getSuperMembersSubstitutor`，缺失按空替换，再交给 `obtainFinalSubstitutor`。

1. 当前类的入参替换为 raw 时，给声明类生成 raw 替换后合入入参。
2. 否则用声明类、祖先替换和语言级别创建类型，再用入参替换该类型。结果是类类型则重新 `resolveGenerics` 取替换，否则保留祖先替换。
3. 方法另过 `checkRaw`。已处于 raw 路径、方法非 static 且所在类有类型形参时，将方法自己的类型形参也变为 raw。这里使用的 raw 位包括上层传入状态，和第 1 步的局部判定有别。

## 没有名字提示时

`processClassMembersWithAllNames` 先查取消，创建或复用 visited，将当前类加入，已有则返回 true。发持有者事件后以字段（129）、方法（184）、类型参数（326）、内部类（355）的顺序处理。方法逐个 `checkRaw`，替换对象未变时复用原状态。来自本类的类型参数分支用 `ResolveState.initial()`。来自引用列表或修饰符列表时不访问内部类。以上本层执行遇 false 可以即时退出。

引用列表来路到此为止。其余在 417 调 `processSuperTypes`，走 `ScopedClassHierarchy.getImmediateSupersWithCapturing`，逐个在 106 计算最终替换，117 递归处理，沿用 visited、原 last、原 place、语言级别、raw 位与搜索范围。某个直接父类型返回 false 后仍处理其他父类型，最后统一返回是否允许继续。这里用的是捕获过的直接父类型，按名表则逐层展开修正过的 `getSupers()`。

## 对照位置

Rivo 基线 `76d1a4b` 中 `crates/java/src/resolve/api/fields.rs`、`dispatch.rs::edges`、`recovery.rs::method_candidates` 分别消费字段、覆写和方法候选。复核时区分“当前类直接声明”“按范围所见的祖先列表”“按形参替换后的方法视图”“需要具体位置的扩展方法”。把同名筛选前移到无位置信息的全量列表会丢失最后一项。缓存的下一层是 `ClassInnerStuffCache`，作用域和签名的下一层是 `ScopedClassHierarchy`、`JavaClassSupers` 与 `PsiSuperMethodImplUtil`。
