# 表达式空性与读写位置

IU-263.8311.190。`DelegationContract.mapReturnValue` 在 143 调 `NullabilityUtil.getExpressionNullability(expression)`，单参数重载使用 `useDataflow=false`。另有显式开启数据流的调用者。两者都可能经 `DfaPsiUtil` 还原声明空性。

## 先看表达式

1. 去括号，无表达式给 UNKNOWN，类型是 null type 给 NULLABLE。new、其他字面量、多元表达式、函数式表达式或基本类型给 NOT_NULL。此后取工程 dumb 状态。
2. 三元缺分支给 UNKNOWN。141 识别 == null，155 如果被比引用等价于假分支，只查真分支。170 对 != null、183 等价于真分支时只查假分支。否则启用数据流且非 dumb 在 205 读 `CommonDataflow.getDfType` 再经 DfaNullability 转换。其余先算真分支，未知立即退出，再算假分支，只有相同值保留。
3. 类型转换递归操作数，简单赋值递归右侧，复合赋值给非空。其余表达式若启用数据流且非 dumb，在 330 统一查数据流。
4. 引用在 353 解析。非解构列表内的模式变量直接非空。其余在 dumb 时未知，局部变量或参数在 427、444 还要求存在代码块且实际不再赋值。465 对结果类型与目标调用读空性。方法调用及模板表达式只有非 dumb 才在 495 解析，找到方法才在 512 查读空性。其他未知。

`ExpressionUtils.getReferenceExpressionFromNullComparison` 要求去括号后为指定操作符的双操作数多元表达式。任何一边类型为空类型都可，另一边去括号后必须是引用。这与[轻树返回推断](return-inference.md)对右侧字面量的限制不同。

`JavaPsiEquivalenceUtil.areExpressionsEquivalent` 调 `PsiEquivalenceUtil.areEquivalent`。同对象立即通过。其余要求存在节点且种类一致，去空白和注释后的子项数与次序相同，递归比较。叶子 textMatches，均为 diamond 类型元素时还要求推断结果相等。左侧有引用则右侧也必须有，解析结果 Comparing.equal 或额外比较通过。额外比较仅对两个形参，两者都在方法或都在 lambda、声明范围互不相交且参数名相同才通过。

`ControlFlowUtil.isEffectivelyFinal` 对形参在声明作用域查所有写引用。局部变量按代码块缓存重复初始化和循环重赋值问题，依赖 PSI 修改计数。用 LocalsOrMyInstanceFieldsControlFlowPolicy 和三个 true 的选项取控制流，AnalysisCanceledException 转无 flow，重复初始化问题集按空处理。仍须在传入作用域没有解析到该变量的写引用。写入判定见[源码副作用](purity-inference.md)。

## 声明的读与写

`DfaPsiUtil.getElementNullabilityForRead` 传 true，ForWrite 和无后缀重载传 false。以下按三参数实现顺序。

* 无 owner 在 6 查类型。无类型未知。写捕获通配时取下界空性，若来源为 ExtendsBound，且上下文的默认 TYPE_USE 非空则改用非空。其他取类型自身空性。有 owner 的基本结果类型给 UNKNOWN，枚举常量非空，56 在 dumb 时其余给 UNKNOWN。
* 76 调 `getNullabilityFromAnnotation`。先问 `NullableNotNullManager.findEffectiveNullabilityInfo`。注解所在有效类为 `com.google.common.base.Predicate` 或 `com.google.common.base.Function` 时直接丢弃。读参数且信息缺失或属于推断来源时，改查[有序父参数](annotation-lookup.md)，取第一个有信息、未标为来自另一声明、为 NULLABLE 且未被忽略的项。写参数不做这个切换。
* 注解信息存在时通常使用它。若结果类型存在、注解并非 NOT_NULL、原声明类型解析为类型形参、信息来自扩展界且当前结果已不再解析到同一个形参，158 改用结果类型及读写方向计算。
* 191 枚举预定义 valueOf 与 values 给非空。211 对 get、remove 名字取最深父方法查询的首项或自身，成员全名匹配 `java.util.Map.get` 或 `java.util.Map.remove` 时只保留结果类型的 NULLABLE，其他给 UNKNOWN。
* 260 对参数再做下面的推断，确定时返回。287 看结果类型空性。无类型或 TypeNullability.UNKNOWN 表示没有结论。若类型非空但该方法的任一标准契约在当前形参位置要求 null，返回 UNKNOWN，已知的其他类型值照用。
* 尚未得结论且读零参方法，343 取[访问器字段](property-fields.md)，356 递归查同一结果类型与字段。只有 NULLABLE 向上返回。其他给 UNKNOWN。

## 参数推断

lambda 用 `LambdaUtil.getFunctionalInterfaceType(function,true)` 的类类型找 SAM 同位形参，按接口替换器替换后解一层通配界。已知空性直接用，否则对 SAM 参数和空结果类型查写空性。JDK Optional.ofNullable 与 Guava Optional.fromNullable 的单参静态匹配给可空。增强 for 的参数取迭代项类型的空性，其他未知。

`inferLoopParameterTypeWithNullability` 对循环值去括号，若是外层增强 for 的形参引用，外层严格包含本循环且声明范围内没有写入，则递归还原外层项类型。`JavaGenericsUtil.getCollectionItemType` 对数组取分量，交集依次取首个非空结果，捕获类型查上界。类类型先解析泛型，在传入范围查同名类。若对象不同，按两边各自范围的 java.lang.Iterable 唯一类型参数转移替换值，再经[父类型投影](supertype-projection.md)还原 Iterable 参数。缺类、非唯一形参、缺 owner 或替换器均返回 null，替换结果本身为空才退到 Object。

Rivo 对照 `crates/java/src/navigation/java_doc/expressions/calls.rs` 的 `Inference::nonnull`、`call_info`，`crates/java/src/annotations/nullability.rs` 的 `null_default` 及 `crates/inspect/src/flow/nulls`。文档的 nonnull 查当前推断缓存中按符号和表达式字节区间记录的非递归调用结果，IDEA 此处可继续判断引用、三元、赋值和类型来源。底层控制流与项目空性配置还要分别核对。
