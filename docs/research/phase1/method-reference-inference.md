# 方法引用在哪一步获得替换和返回约束

IU-263.8311.190。承接 [MethodReferenceResolver](method-reference-search.md) 与[表达式兼容约束](expression-inference.md)。同一个引用既可能正在选成员，也可能是另一个泛型调用的实参。以下偏移按各方法独立计算。

## 查找成员时的匿名候选

`MethodReferenceResolver$1$1.inferTypeArguments` 要求返回约束时直接计算。否则在 32 用引用作 overload guard 键，保护返回 null 则报告递归并交原替换。无目标接口方法时直接用原替换。有方法时以待选方法形参、限定替换和引用建会话。57 标记 throws，70 调 `collectApplicabilityConstraints`，有非 null 替换直接采用。89 首轮化简失败时若有消息，114 按换行合并到候选并交原替换。

若调用者要求返回约束且接口返回非 void 非空，构造器用 composeReturnType，raw 时用空替换。普通方法用下述 getSubstitutor 代入声明返回。返回非空在 235 加返回约束，256 以形参数组和空的实参数组引用、父节点及当前候选调用 infer。`isApplicable` 要求签名存在且已算错误消息为空，然后取两次搜索分类是否非 null，包括第二组的 false。

### collectApplicabilityConstraints

取得接口方法经替换的签名、变长标志、限定类与方法所属类。没有限定类时 105 直接交当前变量的 resolveSubset。其余按方法形参数 m 与接口参数数 n 分支。

* m=n 且不是变长副本，或方法 static 且为变长副本，走逐位置路径。raw 构造器 205 先初始化类形参并清掉局部替换，其他使用搜索替换。若有方法所属类，通过 JavaClassSupers 按引用范围取继承替换，缺失记错误。逐个在 385 添加类型兼容约束，目标是按变长位展开且代入推断变量的形参，来源是按该接口参数为上下文捕获后的类型。
* 余下在 407 检查 `isResolvedBySecondSearch`，不满足 410 跳到 904，不追加这组约束。满足时把接口首参当接收者。raw 限定类先用 StrictSubtypingConstraint.getSubclassType 查首参投影，捕获后求父类替换。若取得替换且方法不泛型，并且接口只有一项或接收替换仍为 raw，534 直接交映射到声明类的替换或接收替换。否则 542、641 把接收和声明类替换并入现场。
* 限定为数组类时 674 返回 null。一般类 708 对限定类类型和捕获的首参加兼容约束。重新求搜索及声明类替换后，在 895 把方法第 i 项和接口 i+1 项配对。捕获上下文仍用接口第 i 项。常规结束 905 返回 null，含义是由调用者继续求解已登记的约束。

## 引用作为外层实参

`PsiMethodReferenceCompatibilityConstraint.reduce` 要求目标函数式且其 ground target 能找到接口方法。31、89 分别处理失败。取得接口签名、替换后接口返回、显式类型实参和限定来源，179 按 exact 分流。

**精确引用**。用潜在适用成员建替换，逐项覆盖有显式值的类型形参。类候选的方法参数表视作空。若接口参数恰好多一项，取得的限定类型可以解析成类才 398 对限定类型和首参加严格子类型约束，接着 463 逐个错一位加兼容约束。个数相同 544 正常逐项加入。其他数目在 572 登记方法引用形参不匹配并失败。实际来源均在引用处做顶层捕获。

目标有非 void 返回时先试 Object.getClass 特殊返回，否则取方法声明返回。若为 void，661 登记错误并失败。类或构造器没有返回类型且限定类存在时 720 用限定类与 EMPTY 建类型。存在实际返回时先代入替换，再按 registry 分支捕获，780 对目标返回和已代入推断变量的实际返回加兼容约束。

**非精确引用**。825 要求接口每个实参类型已 proper。advancedResolve(false) 无目标在 875 记错并失败，893 不适用的方法候选也失败。目标返回为空或 void 时不再核对返回。其余对方法处理，构造器以所属类和空替换建类型，普通方法先试 getClass 特例。

* 引用未写显式类型实参，构造则看类的类型参数，否则看方法的。返回提到这些参数时 1152 以引用为上下文初始化边界，1167 收适用约束，1187 登记返回约束后直接成功。
* 其余若声明返回 void 则 1214 以该支的错误键失败。逐项写入显式方法类型实参。raw 限定类取不到接收者参数化时，若不可能第二次搜索则 1353 补类的推断变量，否则擦除返回。代入替换、按配置捕获后 1415 加兼容约束。
* `unsound.capture.conversion.java.spec.change` 在同版 intellij.java.psi.impl.xml 的注册默认值为 false。默认在 762 或 1397 执行 captureToplevelWildcards，开启才绕过。两处属于外层实参化简。

## 替换与最终返回检查

`getSubstitutor` 默认以限定替换起步。两类都已知时，raw 路径仅对方法且第二次搜索可能时由接口首参取得限定类的非 raw 子类型投影，成功则捕获后取父替换，无则 EMPTY。非 raw 回到 getTypeToSearchSubstitutor。限定类深继承方法声明类时再投影一次。

`PsiMethodReferenceUtil.isReturnTypeCompatible` 要求有接口方法，接口返回为空或 void 时接受。其余向 `getMethodReferenceReturnType` 取实际返回。`PsiTypesUtil.isGetClass` 核对名字和声明类为 java.lang.Object。限定类型可取到且作用域内 java.lang.Class 正好一个类型参数时建 `Class<? extends 限定类型>` 并捕获。普通方法声明返回 void 原样交回，其他用结果替换。数组类候选要求唯一组件类型参数，代入值为空失败，否则生成数组。无显式返回且有所属类则以类和结果替换建类型。最后做顶层捕获，再看接口返回是否可从实际返回赋值，按调用者是否提供错误容器记录两者的规范文本。

`76d1a4b` 的 `crates/java/src/resolve/functional/references.rs` 用函数式输入和 inherited 映射交 applicable，`resolve/constructors.rs::constructor_reference` 另选构造目标。不能把最终返回兼容、推断中产生的约束、首参能否作接收者归并为一个成功位。
