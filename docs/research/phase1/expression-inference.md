# 表达式兼容约束怎样进入嵌套推断

IU-263.8311.190。`ExpressionCompatibilityConstraint.reduce` 输入表达式 E、当前目标 T、methodArgument 位。上游见[初始和额外约束](inference-inputs.md)。数字为方法内 JVM 偏移。

## 独立表达式

19 取 E.getType()。28 分 T 是否在本会话中为 proper type。

| 条件 | 后续 |
|---|---|
| T 非 proper，来源为 PsiLambdaParameterType | 返回 false |
| T 非 proper，来源类类型无法解析 | 返回 true，不加约束 |
| T 非 proper，来源非空且不是 nullType | 析取先取 LUB。方法实参若是捕获类型，215 以 getCaptureConvertedNullability 保留空性后 uncapture。228 加 [TypeCompatibilityConstraint(T,S)](inference-targets.md) |
| T 非 proper，T 为类类型、来源为 PsiTypes.nullType() | 260 加 StrictSubtypingConstraint(T,S) |
| T 非 proper，来源为 Java null | 不补约束，返回 true |
| T proper | 来源为空或 42 可从来源赋值即成功。失败 114 记录错误，重新取来源类型展示，缺类型则用表达式文本。成功时若 124 命中非受检转换且 T 不可具体化，138 标记会话 erased |

## Poly 表达式

* 括号内有表达式且不在忽略的函数式树内，加同一 T 和 methodArgument 的内部表达式约束。条件表达式依次处理存在的 then 和 else，switch 遍历各结果，均排除 ignoreLambdaConstraintTree 命中项，处理后返回 true。
* 调用进入下面的化简器，传 registerErrorOnFailure=true。返回 null 为 false，同一会话直接成功。新会话在 515 登记到容器，向父传播变量和名称映射，并逐项复制捕获关系。再按实参列表查当前候选，否则查菱形感知结果。若为 MethodCandidateInfo 且子会话 erased，648 也标记该候选。
* 方法引用在 676 添加专用 PsiMethodReferenceCompatibilityConstraint，lambda 在 710 加 LambdaExpressionCompatibilityConstraint。未落入专门分支则返回 true。

## reduceExpressionCompatibilityConstraint

1. 非 poly 直接交原会话。22 缺实参列表跳 479 也交原会话。28 查 session.getCurrentMethod，仅保存候选的实参表和当前表是同一对象才命中。命中时不再作 diamond 感知解析，未命中才查。普通方法用方法返回和方法类型参数。构造或没有方法的分支若 resolveResult 为 null，232 交原会话，否则取构造所属类或解析得到的类，按空替换建返回类型，先收类形参再拼接构造方法的类型形参。
2. 没有得到类型参数数组且要求记录失败时，474 记录 failed.to.resolve.argument 并返回 null。未要求记录时交原会话。非空的零长度数组仍可创建子会话。
3. 244 选现场替换。新会话使用表达式作为 context 和父策略，276 先把父变量及还原映射传给子。有方法则 322 以其形参、实参和选好的变长形式初始化。327 运行第一轮化简与合并。成功且目标 void，345 立刻交子会话。
4. 有返回类型在 364 登记经现场替换的[返回约束](inference-targets.md)。369 再跑一轮。成功时只有子已 erased、目标不可具体化且目标本身不是父会话推断变量才 399 标记父 erased。404 交子会话。
5. 任一轮失败，407 检查子会话已有错误，451 逐条转交给父，458 返回 null。这个失败与第 2 步的可选通用错误分开。`InferenceSessionContainer.registerNestedSession` 针对返回调用传入 false，其余处理仍遵守此顺序。

`equals` 比较运行时类、methodArgument 和表达式对象相等，hash 也只涉及标志与表达式。目标 T 不参加这个键。`createSelfConstraint` 为返回表达式创建时使用默认 false。lambda 返回非 void 时还会从各个返回表达式递归收集输入变量。

`76d1a4b` 的 `crates/java/src/resolve/specificity.rs::choose` 已区分没有类型的普通引用和未解析的嵌套调用，`recovery.rs::method_candidates` 也查嵌套调用是否存在导航目标。还要区分没有实参表、没有可用方法、无返回约束和子约束失败。不能仅用“未知类型”代表这四种输入。
