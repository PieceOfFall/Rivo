# Lambda 在四个环节的判断

IU-263.8311.190。依赖[接口方法与 ground target](lambda-interface.md)、[临时类型绑定](method-applicability.md)、[表达式约束](expression-inference.md)。数字为 JVM 方法内偏移。目标类型推算、粗筛、候选接受和约束化简各自有返回条件。

## 1. 取得目标

`PsiLambdaExpressionImpl.getFunctionalInterfaceType` 在 3 调 `LambdaUtil.getFunctionalInterfaceType(this,true)`，6 再取 ground target。公共查找先跨外层括号和条件表达式，若位于条件位置直接给 boolean。60、71 依次查原表达式、最外层表达式的 ThreadLocalTypes。

* 非空绑定直接用。数组初始值取数组组件，强转取 castType 且优先提取交集的函数式分量。变量声明无法从推断类型得到目标，其他用变量类型。赋值时排除左侧，取左表达式的类型。return 问最近的方法或 lambda，lambda 体看外层接口返回类型。switch 只对确认属于结果集合的表达式向外递归。
* 实参中按第一个包含表达式的参数位置，越过匿名类，348 问上层调用的 diamond 感知结果。若有元素，451 直接取对应方法参数类型。变长越界复用最后一个，省略号取组件。tryToSubstitute 为 false 时返回这一类型，否则 `getSubstitutedType` 在 92 以表达式作 graph guard 键，是否允许记忆为当前不在重载栈。raw 方法候选取擦除，其余用结果替换。
* 只有解析元素为空才在 373 走多结果恢复。`getCallCandidates` 对 diamond 在递归保护内取静态工厂，优先保留不存在“实参类型直接解析回自己这个形参”映射的结果。过滤后为空则保留原数组，保护返回 null 才用空表。普通调用 69 调 multiResolve(true)。`tryGetFunctionalTypeFromMultiResolve` 对每一项求上述参数类型，只要任一为空或与首项不相等即给 null，全都相同才交该类型。
* `processParentOverloads` 有直接的 expectedTypeByParent 就返回 false。仅穿透括号和条件结果臂，在实参环境枚举同一来源的结果。单结果直接计算，多结果对每项额外加 overload guard。按 HashSet 去重后逐个交非空类型。已进入父调用枚举即使没有交付也返回 true。

## 2. 形态与潜在兼容

`hasFormalParameterTypes` 逐参数要求有类型元素且不是 inferred。零参数自然为 true。`getBody` 只认最后一个孩子为表达式或代码块。`isPotentiallyCompatible` 先要求接口方法存在，参数个数完全相同。

* void 接口对块检查所有 return 都无值。表达式体必须是赋值、自增减、方法调用、非数组 new 或非物理引用之一。
* 非 void 接口接受表达式体或 value-compatible 的块。`isValueCompatible` 用 lambda 自身作 overload guard，递归保护返回 null 时失败。`isValueCompatibleNoCache` 19 建 NO_CONST_EVALUATE 控制流，自带策略不跟踪引用变量，接纳参数和局部变量。若起止都非 -1 且 55 的 canCompleteNormally 为真，失败。AnalysisCanceledException 被此处捕获，随后仍走 71 对所有 return 的检查，有无值 return 则失败。不能把该异常当作全部检查取消。

## 3. 候选接受

`isAcceptable(left, method)` 对交集逐分量，任一单参数重载接受即成功。其他查最近实参列表。若该表正在重载检查且给了方法，显式形参且对适用性不 pertinent，或 95 通过 `LambdaUtil.isPotentiallyCompatibleWithTypeParameter`，提前成功。

后者读取 `JDK8042508.bug.fixed`。同版 intellij.java.psi.impl.xml 注册默认 false，调用点缺项也传 false。关闭时必须存在外层调用且未写显式类型实参。用 lambda 所在位置与末参数下标较小者，声明参数类型解析为本方法自己的类型参数时通过。打开后不检查上述调用是否显式给参，仍要核对位置和类型参数归属。

105 求 ground target，111 粗筛失败拒绝。若当前表在重载栈且形参隐式，粗筛成功即接受。其余要求抽象方法存在且没有自己的类型参数。显式 lambda 按已替换的抽象方法签名比较每个参数，双方的省略号都转数组后要求相等。声明返回类型空或 void 时成功。其他在 323 临时绑定目标，要求 `checkReturnTypeCompatible` 没有问题。

该辅助方法用 LinkedHashMap 收集位置和消息。非 void 目标遍历有值返回，实际类型非空且不可赋值时报类型不符。有多余 return 语句时记录各无值 return。若无有值表达式且不 void-compatible，才记录整个 lambda 缺值。另有独立 void 调用路径，块内每个有值返回报 unexpected.return.value，表达式体尝试按语句解析，不是合法语句表达式时按是否 void 给不同错误，IncorrectOperationException 在这里被捕获。空问题表最终返回 null。

## 4. LambdaExpressionCompatibilityConstraint.reduce

* 4 检查函数式类型，45 计算 ground target 时关闭显式参数路径的最终可赋值检查。未得合法函数方法、参数数目不等各有独立错误，依次在 31、88、169 登记后失败。
* 显式类型在 233 每位加入 TypeEqualityConstraint，左为 lambda 参数类型，右为接口参数经替换及推断变量代入后的类型，258 再加原目标与 ground target 的 StrictSubtypingConstraint。隐式参数在 319 逐个验证代入后是 proper，否则失败。
* 接口返回非空才进体检查。void 要求可 void 的块或语句表达式，否则 416 报错。非 void 块必须 value-compatible，否则 451 报错。按所在调用取嵌套替换，作用于已代入接口替换的返回类型。检查 proper 时，只有能解析到推断变量且出现在该嵌套替换值域内的类类型才作变量。
* proper 且隐式形参时只对非 poly 返回在 629 做 areTypesAssignmentCompatible，失败时按实际类型是否已知记录类型或表达式文本并立即失败。其他情形 556 排除被忽略的函数式树，574 为每个剩余返回添加 ExpressionCompatibilityConstraint，默认 methodArgument=false。

`76d1a4b` 的 `crates/java/src/resolve/functional/mod.rs` 中 possible_functional_target 会对 lambda 问参数数量，`functional_inputs`、`functional_return_type`、`discards_result` 另取上下文。`resolve/applicability.rs` 的 accepts_functional_argument 负责候选适用性的一部分。控制流生成、接口继承签名和赋值转换的下层实现仍是独立依赖。
