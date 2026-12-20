# Lambda 的接口方法和无通配符目标

IU-263.8311.190。`LambdaUtil`、`FunctionalInterfaceParameterizationUtil`。供[适用等级](method-applicability.md)、[具体性](method-specificity.md)及[表达式约束](expression-inference.md)使用。方法内偏移来自同版 class。

## 单抽象方法的来源

`getFunction` 仅对非空、接口且不是注解类型的类使用依赖项目 PSI 的缓存。`calcFunction` 在 9、16 有两步快速排除。

* 自身 getMethods 中 abstract 且名字不为 equals、hashCode、toString 的方法超过一个即排除。这里按数量，不查具体签名。
* `InheritanceUtil.processSupers(..., true, ...)` 收集相同口径的抽象方法名，另收集 default 方法名。集合相减后超过一个不同名字也排除。
* 25 的 `findFunctionCandidates` 仍需要取得真正的可见层次签名。18 收 `PsiSuperMethodUtil.collectOverrideEquivalents`，23 遍历 getVisibleSignatures，只取 abstract 且非 static。等价组超过一项时，如存在非 abstract 且 `!MethodSignatureUtil.isSuperMethod(该方法,当前抽象方法)` 就跳过当前项。
* 203 对剩余签名递归检查父签名，任一叶子方法声明在 `java.lang.Object` 且 public 即排除。此处依赖真实继承关系，和快速步骤仅按三个名字过滤有所不同。
* `hasSubSignature` 逐个尝试做代表。另一项与它不相等时，仅在另一项有类型参数且来自不同声明类时，70 的 skipMethod 才可跳过该差异。首个能覆盖所有项的返回 singleton，否则仍交原列表。`calcFunction` 仅接收长度一。
* `getMethod` 对 MethodSignatureBackedByPsiMethod 直接取方法。其他按名含父类查找，把声明类与目标类不同时的父类替换代入，取首个签名相等者。`getFunctionalInterfaceReturnType` 先把返回放到接口继承环境，再应用接口实际泛型替换。`getSubstitutor` 从接口解析替换出发，对接方法所属类到派生接口的父类替换，逐键先以已有替换代入新值再 put。

## 交集归一化

`normalizeFunctionalType` 尝试 `extractFunctionalConjunct`。没有成功时保留原类型。依次看交集各分量，跳过类型参数。首个有函数签名的保存为 commonClass 和 commonSignature。其余有函数签名者要求 83 的 areSignaturesEqual，冲突返回 null。候选分量每次更新，最终保存的是最后一个有同签名的分量。

还要从首个类取得方法。对其他每个分量，161 取 `getTargetMethod`，先按基准方法空替换签名含父类查方法，再找基于它的实现。若实现非 abstract 且 208 的 isLambdaSubsignature 为真，则整个提取失败。该判断先对原始方法签名做双向 isSubsignature，至少一向成功，接着代入各自的继承和实际替换，再要求至少一向成立。

## ground target

`getGroundTargetType` 先做交集归一化。解析后若目标类自身类型形参的实际替换中没有 PsiWildcardType，原样返回。存在通配符才分两条路径。

1. 显式写形参类型的 lambda 用 `getFunctionalTypeExplicit`。要求接口类、抽象方法和方法所属类均存在，类类型形参数与实际个数相同，方法参数数与 lambda 相同。取抽象方法声明类相对接口的父类替换，再建以 lambda 为上下文、接口类型参数为变量、现场为 EMPTY 的会话。每个位置让显式参数类型与代入父类和推断变量后的方法参数类型形成相等约束。
2. `repeatInferencePhases` 失败给 null。取 getInstantiations，明确有键才用新值替换，没键保留原类型实参。构造参数化类型，必须 isWellFormed。默认还要求原接口可从新类型赋值。`LambdaExpressionCompatibilityConstraint.reduce` 在此处传 performFinalCheck=false。若结果仍有 wildcard，再走下面的无通配符处理，后者自身仍做可赋值检查。
3. 其余进入 `getNonWildcardParameterization`，普通参数保留。如果该类型参数任一声明上界提及同类形参集合，必须有 wildcard 的显式 bound，直接取它，没有则失败。无此依赖时 super 取其 bound，其他从显式 bound 或 Object 开始，按顺序和每个声明上界求 greatest lower bound。
4. `isWellFormed` 用新数组作全类替换，逐项对代入后的 extends 界调用 `GenericsUtil.checkNotInBounds(...,false)`。任一不满足即失败。无通配符路径最后创建类型，原接口不能从其赋值也给 null。

`76d1a4b` 的 `crates/java/src/resolve/functional/mod.rs::descriptor` 单列平台类型。源码路径遍历接口继承，跳过 static、default、private 和 object_method，按成员替换后的输入、输出以及名字要求唯一 Shape。`possible_functional_target` 在无法取得 Shape 时依然可能允许继续。与 IDEA 的两步快速排除、覆盖等价签名和后续 ground target 要分开核对。

这里显式参数分支的 259 只运行 repeatInferencePhases。274 的 `InferenceSession.getInstantiations` 以 EMPTY 开始，按变量顺序查询 getEqualsBound，用已有替换代入，只有不等于 nullType 的结果才写回该声明参数。没有调用通用的 resolveBounds 来猜所有剩余参数。
