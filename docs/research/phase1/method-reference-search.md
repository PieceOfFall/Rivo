# 双冒号右侧怎样选出成员

IU-263.8311.190。`PsiMethodReferenceExpressionImpl` → `PsiImplUtil.multiResolveImpl` → `MethodReferenceResolver`。下列数字是所列方法内的字节位置。恢复不完整引用、枚举潜在目标和选择适用候选分开处理。

## 位置、缓存、精确性

首个子节点为表达式或类型元素才是 qualifier，末项必须为标识符或 new 才是名字。范围优先名字，其次双冒号，均无则报错。canonicalText 是完整表达式。`isReferenceTo` 只接受方法，标识符预比方法名，new 要求构造器，最后按 PSI 等价检查 resolve 结果。`advancedResolve` 恰一项才交付，其他为 EMPTY。有临时类型绑定时绕过公共解析缓存，见[缓存](resolve-cache.md)。

`isExact` 只看 getPotentiallyApplicableMember 是否非空。结果依赖全局 PSI 修改计数和当前表达式。`getPotentiallyApplicableMemberInternal` 如下。

* 无限定类，或限定符是引用表达式且解析成自身有类型参数的类，60 对应后者，均不精确。普通标识符 92 查含父类的同名方法，无项退出。多项 124 改为从所有可见层次签名取同名方法，仍空退出。
* new 对数组类要求仅有一个类型参数，取替换后的组件，在 332 合成单 int 参数、返回该组件数组的临时方法。普通构造引用 339 查构造器。没有对应方法数组时退出。已有数组但零构造器时结果为限定类本身。
* 有方法时 390 逐个问可访问性，只接受恰一项。422 排除 varargs，434–456 对有类型参数的方法要求引用中给出了非空显式类型参数元素。这一步没有按目标函数签名筛掉一批重载后再决定精确性。

## 限定符和首参

`PsiMethodReferenceUtil.getQualifierResolveResult` 输出类、替换、isReferenceTypeQualified 三项。

* 表达式类型是交集时只留类类型分量，按序 putAll 各自替换，以这些分量为界建临时类型参数。捕获取上界，普通数组经 getArrayClassType 按组件和上下文语言级别变数组类，再求泛型解析。这些按表达式限定处理。
* 若仍无类且表达式是引用，用 advancedResolve(false) 解析到类才标记为类型限定。没有表达式时对类型元素做数组转换和泛型解析，得类才标记为类型限定。`getTypeToSearchSubstitutor` 检查 typeParametersIterable，至少一个实际为通配符才对整个限定类型捕获顶层通配符，解析后取其替换。
* `isSecondSearchPossible` 要求函数式参数表非空，首项不是 primitive，引用不是构造，`isStaticallyReferenced` 为真（无表达式或引用表达式解析为类），并且限定类按替换构造出的类型可从首项赋值，首项数组要先转数组类。`isResolvedBySecondSearch` 还要求固定形式时接口个数等于方法个数加一，或变长形式时接口至少一项且方法非 static。

## 构造和声明遍历

`MethodReferenceResolver.resolve` 先取限定类和搜索替换。缺类、名字不是标识符且不是构造时给空。74 排除 enum、abstract 或类型形参的构造。按[函数式接口](lambda-interface.md)取方法、签名和返回类型。

* new 且没有声明构造器，若接口返回非空则按限定类构造返回类型，raw 时用 EMPTY。以类形参建会话，返回类型代入变量后非 proper 或接口返回非 proper 才在 242 加返回约束并 infer。签名未知时可用类候选。普通类要求零个接口参数，且无外部类或不在对应静态环境。数组在 309 要求恰一个非空参数，能给 int 赋值或是解析到类型参数的类类型。成功 323 给 ClassCandidateInfo，否则空。
* 常规路径使用专门的 MethodCandidatesProcessor，允许变长，候选显式类型参数仅在方法有类型参数且引用有实际项时传，否则 null。构造以类名，其余以名字文本查。表达式为数组或 super 时不设访问类，其他设限定类。类型限定且 495 判为静态环境时发 START_STATIC。嵌套 static 类直接不算此处的静态环境。其余以声明类或外层包含类为边界，当其不是引用的祖先时边界为空，问 getEnclosingStaticElement。531 带搜索替换处理声明，lastParent 与 place 都传引用，539 取结果。

## 潜在兼容与接受

`isPotentiallyCompatible` 先要有接口方法，临时绑定目标类型并运行解析器，但把冲突消解换成 DuplicateConflictResolver。若结果是类直接接受。方法在类型限定加普通名字时静态偏移 0、实例偏移 1。形参数等于接口参数数减偏移即通过，变长也允许接口本身变长或接口参数数至少为形参数加偏移减一。其他语法只接受非 static 方法，按偏移 0 作同样判断。

`isAcceptable` 对交集任一分量可接受即通过。重载检查有方法时，exact 且非 pertinent、或 LambdaUtil.isPotentiallyCompatibleWithTypeParameter 命中，可以提前通过。取 ground target 后先要求潜在兼容。重载中的非 exact 到此通过。其余在临时目标下 advancedResolve(false)，拒绝不适用的方法候选和空元素，最后查返回兼容。

## 两组消解

`MethodReferenceConflictResolver.guardedOverloadResolution` 无接口签名或空列表给 null，单项直接交付。先按共用[父签名和可访问性](overload-order.md)处理，每步剩一即返回。129 检查第二次搜索可能性。逐项 `isApplicableByFirstSearch` 用三值结果，true 入第一组，false 入第二组，null 不入组。

1. 取 getSubstitutor(false) 后 48 还读 getInferenceErrorMessage，非空放弃。固定副本可继续。变长副本只在方法声明变长且接口方法不是变长时继续。
2. 有可能的接收者且为变长副本，120、134 分别测试偏移 0、1。若都通过，则按方法是否 static 返回 true 或 false。其他先尝试不移位，固定要求个数完全一致。若成功且为 static 接口方法，声明接口必须和限定类等价，否则直接 null。未通过才在允许第二次搜索且变长或个数多一时尝试偏移 1。
3. `isCorrectAssignment` 只查 min(方法参数数,接口参数数−偏移) 项。每个接口参数取 i+偏移，捕获上下文用接口声明的第 i 个参数。变长最后一项可赋给数组或组件。失败在 123 或 140 标记候选不适用。循环后另查变长的最低个数，不再逐项检查多出来的尾部。
4. 类型限定且普通名字时，272、301 各自筛适用等级，固定为 3，变长为 2。295、324 对**副本**各自作具体性比较，offset 为 0、1。同一对象不比较，固定形式且两方法声明个数不同时也不比较。332 尝试第一组比较后恰一项且 static，另一组经等级过滤的原列表不能有实例方法。350 对第二组做反向判断。都不决胜则 364 清原冲突表，按第一组比较结果、第二组比较结果填回，可能为空。
5. 其他语法在 396、416 先以 3 再以 2 调 resolveConflicts，直接修改分组。各组仍独立筛实际最高等级，但 checkSpecifics 使用传入等级。等级不同只有较高组恰一项才赢，相同要求两组合计恰一。如果最终两组都空，在此路径保留原冲突表并返回 null。否则 452 清表后按两组顺序重填。

`76d1a4b` 的 `crates/java/src/resolve/functional/references.rs::method_reference` 已从目标形状取首参并检查接收者转换，按 static 标志分组，只有一组非空时 choose，其他交回原 overloads 歧义集合。IDEA 的两组首先由偏移可用性产生，随后才有静态校验。还须区分接口为空、两组都没收项、唯一但不适用以及真正绑定。
