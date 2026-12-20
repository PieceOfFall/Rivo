# 从调用的目标类型到返回约束

IU-263.8311.190。承接 [InferenceSession.doInfer](inference-container.md) 与[变量初始化](inference-inputs.md)。数字为方法内指令位置。

## 目标类型从哪里来

`getTargetType` 允许推断外层，`getTargetTypeByParent` 和 doInfer 的内部调用不允许。前两个包装方法若得类类型，还按当前 context 调整语言级别。`getTargetTypeFromParent` 如下。

1. 1 调 `PsiTypesUtil.getExpectedTypeByParent`。跳过外层括号。若为变量初始化且同一表达式，用变量类型，推断类型元素则空。普通等号赋值的右侧取左类型，nullType 除外。return 查最近的方法或 lambda，方法取返回类型，lambda 留给后续。if、条件循环或条件表达式的条件为 boolean。数组初始化从 new、变量或外层数组初始化的期望数组类型取一层组件。
2. 未得到类型且位于表达式列表，向上跳过匿名类到外层调用。若外层列表在重载栈，83、90 只读临时绑定。否则 99 做 diamond 感知解析，无元素在 122 标记 `Overload resolution failed` 并返回 null。这与普通的无目标不同。解析为方法时必须允许推断父或方法无类型形参，才按候选变长位、结果替换和原 inferParent 在 198 调 [getTypeByMethod](method-applicability.md)。
3. 条件表达式向外递归。lambda 体或 return 中不跨方法找到的 lambda，先从 lambda 的外部取目标，失败试 ThreadLocalTypes。两者均转 ground target 再取函数式接口返回类型。若都无结果且禁止推断父、lambda 去括号后在实参列表中，直接给 null。其余才用 lambda 自身的函数式接口类型。
4. 296 取得最近外层 switch 的结果表达式集合，包含当前 context 才在 312 向该 switch 递归。仍无则空。

## registerReturnTypeConstraints

先用当前推断变量替换返回类型 R。目标记为 T，兼容约束构造顺序始终是目标在前。

* 会话已 erased 时 31 用现场替换解析本次全部变量。56 登记 T 与已代入并擦除的 R。
* 否则 63 用 `FunctionalInterfaceParameterizationUtil.isWildcardParameterized`，交集先试提取函数式分量，要求能解析类，且该类自己的某个类型形参在替换后为 PsiWildcardType。成立后 70 求 R 的泛型类，无法取得就没有新增约束。102 捕获顶层通配符，131 建新变量。构造新的参数列表，只有捕获项依次用新变量替换，其余保持。240 把变量数组和**原 R**加入捕获记录，254 登记 T 与重建类型。
* `initFreshVariablesForCapturedBounds` 3 查 `javac.fresh.variables.for.captured.wildcards.only`。同版 intellij.java.psi.impl.xml 注册默认 true，个人覆盖另计。开启时先收捕获位置的声明参数，把其余位置存为 restParamSubstitution。97 只初始化这些捕获参数，若其原 wildcard 为 proper，173 写 ORIGINAL_CAPTURE。关闭时 188 初始化全部声明参数。调用端消耗新变量的索引仍只在遇捕获时递增。
* 否则 `shouldResolveAndInstantiate` 只检验 R 本身就是本会话推断变量。T 为 primitive 且 UPPER、LOWER、EQ 任一可拆箱，或 T 为类且满足下述非受检转换或通配参数化条件，283 先求该单变量。替换非空则 313 捕获顶层通配符后 319 登记兼容约束，替换为空不补其他约束。未提前求解 335 直接登记 T 与 R。
* 非受检条件要求 T 非 raw，EQ 或 LOWER 中有可对 T 发生 unchecked 的界。另一条要求 T 没有通配参数化。先两两比较 LOWER，找共同泛型类，把两边从各自类型投影到该类，对每个声明参数代入并提升边界。双方结果非空且 TypesDistinctProver.provablyDistinct 成立即命中。再查 LOWER 和 EQ 中是否有带通配参数化的类型。这里仍需单独核对 distinct 证明内部的保守返回。

## PsiUtil 和 PsiCapturedWildcardType

`captureToplevelWildcards` 对非类或无法解析的类直接交原类型。`getSubstitutorWithWildcardsCaptured` 遍历 typeParametersIterable，104、107 先给每个实际为通配符的参数建捕获对象放入统一替换。没有变化则外层保留原值。第二遍 239 才用完整捕获替换求每个上界，非空 253 写入。262 更新复制的原映射，301 重建类类型，外层恢复原类型可空性。

* 每个对象的上界起始为 Object。`captureUpperBound` 以非 super 的原 bound 起步。声明各 extends 界用 substituteIgnoringNullability，若原界与替换界都是数组且彼此都不能赋值就跳过这一项。当替换界是另一个捕获时循其内部上界查环，遇到当前捕获返回 null。否则依次在通配符的递归保护下求 greatest lower bound。null 结果不覆盖初值。
* `getLowerBound` 仅 super 交原 bound，其余 nullType。`getUpperBound` 对无参数的 extends 捕获直接给原界。其他在捕获保护栈为空且允许时再次对存储上界捕获。显式 bound 存在就合并其可空性，缺 bound 且不在默认非空书写位置时与 UNKNOWN 求交。
* 书写和捕获位置分别缓存。书写处属于模式类型时不按默认非空处理，否则看 wildcard 自己的 PSI context，没有才看捕获处。默认值来自 NullableNotNullManager.findDefaultTypeUseNullability 的 NOT_NULL。捕获对象自身可空性在 extends 时取原通配符，其他若捕获处默认非空取值上界的 inherited，否则 UNKNOWN。`getCaptureConvertedNullability` 对 extends 先去 inherited，再和类型参数的非继承可空性 meet。
* `equals` 先要求捕获 context 等价，任一为 super 时两 wildcard 要相同。context 不是类型参数时参数本身也须等价。有参数则保护性比较存储上界，递归返回 null 或比较相等就接受，否则再比较 wildcard。hash 取上界和 context。不能用展示字符串替代这个身份。

## TypeCompatibilityConstraint.reduce

T 和 S 均 proper 时 30 直接 `isAssignable(T,S)`，失败登记源与目标的不可转换错误。否则 S 为非 void primitive 且可装箱时加入新兼容约束。T 为非 void primitive 且可装箱时 198 加入的是**相等约束**。218 命中非受检转换则 225 标记会话 erased 并通过。剩余 243 转严格子类型约束。

`isUncheckedConversion` 的目标为非 raw 类时，从来源类或交集中的类分量检查。两类均解析且来源不是推断变量，按目标、来源和来源替换取 class substitutor。若非空且目标对此替换为 raw，命中。替换不存在时只有目标为推断变量、来源 raw 才看该变量的非 proper 上界能否解析为来源或其子类。相同维度数组则对深层组件递归。

`76d1a4b` 下 `resolve/diamond/context.rs::expected_in_context`、`resolve/types/inference.rs::member_params`、`read_receiver`、`complete_bounds` 分担目标和读写界限。原始身份、捕获上下文、可空性和新变量间约束需要逐层对照。未验证某个请求一定经过任何特定开关。
