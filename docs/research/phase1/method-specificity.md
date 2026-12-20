# 两个方法怎样比较具体性

IU-263.8311.190。上游 [checkSpecifics](overload-order.md) 把较后者作为方法 1，较前者作为 2。下列位置是 `JavaMethodsConflictResolver.isMoreSpecific` 方法内指令，另标方法者除外。FIRST 删较前的 2，SECOND 删较后的 1。

## 展开比较位置和装箱

* 取双方形参、方法形参变量及 `getSubstitutor(false)` 对应映射。比较长度至少是两形参表较大值，语言至少 8 且任一方法有省略号时再与实参数目取大。长度不足的一侧复用末项，没有形参则取 null。
* 等级 2 才作变长位置处理。若两边都是省略号、声明形参数目相同，且第一声明类存在并且 SDK 早于 7，或在前两条件成立时有至少一个组件是 `java.lang.Object`，两边改成数组且该位置不标变长。317、334、351 对应 SDK 与两边 Object 判断。其他情形对省略号取组件，并把该位置标成变长，即使本位置两边都没有省略号。
* 仅在未标变长的位置比较装箱。表达式参数用 i，预计算参数类型用 i + offset，有预计算类型优先用它。均无则跳过。604、637 取各自替换后的形参是否 primitive 与实参是否 primitive 的异或。分别记录两边是否曾发生，也累计每个位置的布尔值是否相同。
* 仅 2 有装箱时 688 返回 FIRST，仅 1 有时 706 返回 SECOND。位置模式相同继续双向比较。712 跳往 1112 的条件是装箱位置模式不同，只有这条支路且等级 2 才在 1155、1164 双向检查末项替换类型的可赋值性，单向成立者选更窄的一方。位置相同但双向比较没决胜的 1109 直接去 1197。

## 目标上下文与实参分类

`PsiPolyExpressionUtil.isPolyExpression` 对函数式表达式为真，括号向内。带菱形的 new 与 switch 看是否处在赋值或调用上下文。条件表达式还要求无法合并为布尔、数值或 NULL 类别。普通方法调用要求相应上下文且无显式类型实参，解析不到方法或返回类型提到本方法类型参数才为真。

上下文向上跳括号，实参列表、数组初始化、条件表达式中为调用或外部也是 poly 的情形、PsiUtil.isCondition、return、简单等号赋值、非推断 var 的变量声明、lambda 都有入口。switch 结果需在规则表达式语句、break、yield 或 throw 这几种父路径下，向上找 switch 不跨成员或 lambda，确认在结果集合且 switch 自身有上下文。var 判断同时查 LVTI 特性与推断类型元素。

`isExpressionOfPrimitiveType` 对非 poly 取实际类型，以 primitive 且不为 nullType 为准。poly 的 new 和函数式表达式为假，括号递归，方法调用看解析方法的声明返回类型，条件或 switch 看 `isBooleanOrNumeric` 是否非空。类别判断中方法调用只把**限定符替换**应用到声明返回，避免借最终方法推断结果。条件两臂类别一致保留，NULL 可让给另一臂，无法合并给空。switch 有一项无类别即空，忽略与已有非空类别并存的 NULL，非 NULL 冲突给空。独立表达式以及非菱形 new 可直接看类型。

## 两方向的替换和选择

1. 语言低于 8 用候选 site 替换，至少 8 则仅遍历声明类的 typeParametersIterable，用 site 对每项的值另建映射。725 把第二份 putAll 入第一份，对两方形参表分别替换。
2. 764、805 的 `calculateMethodSubstitutor` 用本方法类型参数、本方原形参表、对方现场类型推断。逐项补 PsiUtil.typeParametersIterable(method)。推断 map 缺键的取现场值，若该参数归本方法且值仍解析成本方法的类型参数则擦除。已有键但值解析为类型参数时用该参数和现场替换重新构造类型。
3. 786 的 applicable12 表示能把 2 的类型用于 1，827 反向。`isApplicableTo` 在语言至少 8、被检方法有类型参数且表达式列表父为调用时，119 交 `InferenceSession.isMoreSpecific(另一个方法, 被检方法, ...)`。其他情况 144 用 [PsiUtil 等级检查](method-applicability.md)，禁止 unchecked，按当前等级允许变长，结果须大于 1。右类型若是类型参数则带现场替换重建。语言至少 8 时先试禁止 unchecked 的赋值，不行且有相应实参才试函数式比较。低于 8 时另核对泛型上界，两个方向各以对向适用性取反作 allowUnchecked。
4. 仅 applicable12 成立，927 返回 SECOND。仅反向成立，936 返回 FIRST。都成立时把 abstract 或 default 视作同一组，仅一边属此组则选另一边。两边都在组内且 1043 覆写等价，替换后两个返回类型非空且 1 可从 2 赋值，1101 返回 SECOND，包括相等的情况。否则 1105 FIRST。
5. 尚未决胜且两个声明类对象不同、有任一 static 时，1235、1276 查深继承并按父签名在前、子签名在后查 isSubsignature，满足时子方赢。1313、1319 还看候选的变长副本标志，只有一方为变长则固定方赢。否则 1346 NEITHER。

## 图推断分支

`InferenceSession.isMoreSpecific(S,T,...)` 的 S 是上述“另一个方法”，T 是被检方法。`LambdaUtil.performWithSubstitutedParameterBounds` 用现场替换代入 S 的显式上界并按交集临时绑定，随后 `isMoreSpecificInternal` 以 T 的类型参数创建独立会话。固定形式断言两边等长，变长则先比较较长形参数减一的位置。

每项 S 取现场类型，T 再代入推断变量，若 T 为 raw 则取擦除。双方是函数式类类型且擦除没有双向可赋值关系时，213 按该位置的实际表达式检查函数式具体性。其他情况下若 T 是 proper type 且 235 不可从 S 赋值则立即失败，否则 256 加入 `StrictSubtypingConstraint(T,S)`。变长时在共同末位置额外加一条严格子类型约束，不重复上一段的函数式检查。315 以 `repeatInferencePhases` 的成败为结果。

## 函数式表达式

非图路径从 `JavaMethodsConflictResolver.isFunctionalTypeMoreSpecific` 进入。递归处理括号、条件两臂和 switch 的全部结果。lambda 必须有显式形参类型，方法引用必须 exact。两边均为函数式类型且双方擦除分别不可从对方赋值，182 才以无会话方式交 `InferenceSession`。有会话路径和无会话路径均取得两方接口方法和各自的替换，逐表达式运行 `argConstraints`。

* 显式 lambda 先代入接口返回类型，T 返回 void 即成功。表达式体取单项，块体取所有有值的 return。两返回都是函数式类且两边擦除互不兼容，153 对返回表达式继续递归。否则只有一边为非 void primitive 时，逐项核对。独立表达式在 S 为 primitive 时须为 primitive，反之须为类类型。poly 返回只允许 S 非 primitive。普通同类情况，有会话在 325 追加 T 返回为目标、S 返回为来源的严格子类型约束，否则 344 要求两者非空且可赋值。
* 精确方法引用先比较两边替换后的接口参数。有会话时 532 每个加 TypeEqualityConstraint，否则直接要求相等。T 返回 void 通过。仅一边为非 void primitive 时，663 取潜在适用成员，必须是方法。S 为 primitive 要求声明返回非 void primitive，T 为 primitive 要求声明返回为类类型。其余同上，765 加约束或 784 直接验证赋值。
* 其他表达式只对括号、条件两臂、switch 所有结果继续，未识别的失败。`PsiUtil.getSwitchResultExpressions` 遍历 body 的语句，规则表达式语句直接收表达式，规则块和普通语句收有值 yield，排除嵌套 switch 表达式，缺 body 为空。

`76d1a4b` 的 `crates/java/src/resolve/specificity.rs` 中 `better` 对相同参数表比较类与接口、覆写及继承层级。不同表受未知、参数长度、primitive 差异和转换限制。先求 best 再要求它优于全体。复核应比较每一对的输入、局部淘汰和剩余顺序，不能只对照最终名字。图推断会话内部的约束化简与求解另查。
