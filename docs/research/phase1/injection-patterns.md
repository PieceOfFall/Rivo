# IntelliLang 如何判断声明满足 Java 位置模式

IU-263.8311.190。沿 [Configuration.loadState](injection-configuration.md) → BaseInjection.loadState → getCompiler，以及 [InjectionProcessor.process](injection-java-context.md) → BaseInjection.acceptsPsiElement 追踪。计数来自[发行配置清单](injection-config-resources.md)的 478 个原始位置，含禁用项。没有执行扩展或运行样本。

## 编译和复用

JavaLanguageInjectionSupport.getPatternClasses 返回 PsiJavaPatterns。PatternCompilerFactoryImpl.getPatternCompiler 按类数组转成的 List 缓存实例，dropCache 同时清空别名表和编译器表。PatternCompilerImpl 构造时收集公开、静态、非抽象且返回类型可赋给 ElementPattern 的方法，保存到 HashSet。

1. createElementPattern 进入同步的 compileElementPattern。先以栈解析调用，构造 Node，字符串参数和方法名做驻留。初态跳空白，要求 Java 标识符开头，后续字符遵循标识符组成规则。方法名与左括号之间允许空白。参数起始可为数字、负号、双引号、嵌套调用或右括号。数字形式读到空白、逗号或右括号后试 Integer.valueOf，失败保留原串。双引号内反斜线转入单字符转义状态，闭合后用 StringUtil.unescapeStringCharacters 还原。嵌套调用保存上一帧，点号将刚完成的节点用作下一调用的目标。完成节点与点号之间可有空白。顶层输入结束返回节点。
2. 语法异常由 createElementPattern 记录后转 ERROR_NODE，空解析结果也建错误节点。onCompilationFailed 在单元测试模式使用 error，通常 warn。LazyPresentablePattern.getCompiledPattern 仅首次编译，错误节点给 ALWAYS_FALSE。对正常节点先递归求目标、再按顺序求各嵌套参数，125 才反射调用。这里抛出的 Throwable 经报告后同样缓存 ALWAYS_FALSE。accepts 和 getCondition 都能触发编译，因此构造[名字预筛](injection-java-context.md)也可能使模式生效。
3. 无目标用静态方法集合，有目标在 20 取实际类的公开方法。findMethod 遍历到首个同名、形参数相等或可变参数且各实参兼容的方法。118 装箱形参类型，171 先做 isInstance，必要时 186 查末个数组的分量类型。非 null 且两者都不兼容就换候选。需要按分量转换或形参多于实参时组装新数组。89 拷固定参数，111 按分量类型分配，128 拷余项，146 invoke。InvocationTargetException 抛原始原因，找不到方法抛 NoSuchMethodException。这里没有使用 Java 源码的重载最具体性排序。
4. 模式文本通过 appendNode 重新输出，方法链用点，参数用逗号加空格，字符串转义并加双引号，错误节点保留原文。LazyPresentablePattern 持有 StringHash.buz 对此表示的 long。equals 要求相同实现类型且在 18 比较该 long，hashCode 在 4 转为 int。注入位置相等不直接使用加载时的原始空白布局。

## 执行与短路

BaseInjection.acceptsPsiElement 首先查取消，再按顺序查各位置，只有启用且模式存在才试 accepts，任一成功即返回。ObjectPattern 先试初始类型，若无其他条件则成功，有条件且对象为空则失败。附加条件按顺序全部满足。PatternConditionPlus 的 accepts 对 processValues 取反，process 回调对值模式的结果也取反。某项成功时回调返回 false 以停止枚举。无值时 processValues 返回 true 表示这项条件未命中。

| 条件 | 同版位置中的出现次数 | 受理规则 |
|---|---:|---|
| psiParameter / ofMethod | 各 410 | 初始对象必须为 PsiParameter。声明范围必须是方法且符合内层模式。带索引重载在 11 先验内层，再在 46、56 核对非负和上界，67 以参数 equals 比对应项。零基位置 0、1、2、3 分别为 347、58、2、1 次。另有 2 次不带索引 |
| psiMethod | 478 | 68 处直接以方法为根，另 410 处位于 ofMethod 内 |
| withName | 479 | PsiNamePatternCondition 对 PsiNamedElement 读 getName，其他给 null。401 次单名称，78 次多名称。String 版用 equalTo，可变参数版用 oneOf。ObjectPattern.oneOf 对单值用单项列表，至少 11 个值用集合，其余用数组列表，按 contains 判断 |
| withParameters | 273 | 0 到 4 个声明类型分别 64、87、83、28、11 次。先取第一个 `..` 所在索引 k，缺失取输入长度。60 无 `..` 要求恰好 k 个形参，81 有则至少 k 个。只核对前 k 个，125 的 `?` 跳过当前类型。其他 149 调 typeEquivalent，先 TypeConversionUtil.erasure，再要求非空且 equalsToText(expected)。例如可变参数末尾的三个点与独立的两点规则不同 |
| withParameterCount | 16 | 等于 getParametersCount，要求 1 到 4 个形参分别 1、4、7、4 次。没有一项同时使用 withParameters。另 189 项未加这两种限制 |
| definedInClass | 477 | 474 次直接字符串转 psiClass().withQualifiedName，3 次用 string().oneOf 枚举 javax、jakarta 两个类名。PsiClassNamePatternCondition 对 getQualifiedName 应用名字模式 |

`PsiMethodPattern$3.processValues` 在 2、8 先查方法所在类。未命中才在 27–30 调 SuperMethodsSearch.search(method,null,true,false)，即检查父方法且不允许静态方法。回调取签名对应方法的所属类，首个匹配将 Ref 设 false 并停止。两重取反后整体为真。继承查找顺序见[父方法搜索](super-search.md)。不能把 definedInClass 简化成当前声明类全名相等，也不能只检查接收者的运行类型。

无索引的两个模式中，RegExp 项在参数上额外用 withName 限制 regexPatterns，并要求所在方法名 regexMatchers。它是唯一没有 definedInClass 的位置。SQL 项要求 org.jooq.DSLContext 的 batch，形参模式写 java.lang.String...。Java 原始位置没有用独立的问号和两点通配参数。通用编译器仍接受这两种形式。

Rust 对照 `76d1a4b` 的 `crates/java/src/resolve/injected.rs`。模式读到的参数身份、类型擦除和父方法应与[签名层](method-signatures.md)共享。该片段处理路径未见上述模式编译和配置驱动的筛选。
