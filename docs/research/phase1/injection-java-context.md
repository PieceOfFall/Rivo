# Java 语言注入怎样找到声明

IU-263.8311.190。[拼接扩展](concatenation-registration.md)的 ConcatenationInjector 在没有可用临时语言时调用 InjectionProcessor.processInjections。下文指它的匿名子类及局部类 `InjectionProcessor$1MyAnnoVisitor`，格式串另外构造处理器。两者存在重写点。

## 名字预筛选

配置 AdvancedConfiguration 的构造默认 DfaOption.RESOLVE，三个注解类分别为 `org.intellij.lang.annotations.Language`、`Pattern`、`Subst`（同包）。setLanguageAnnotation 只在输入非空引用时更新类名和只含此名的集合。拼接注入器重写 areThereInjectionsWithName，名字为 null 时失败，先查 InjectionCache.annoIndex，只有 annoOnly 为假且未命中才查 xmlIndex。

* annoIndex 依赖 Java 语言修改跟踪器和配置。collectMethodNamesWithLanguage 在 4 取 allScope，25 限定用法为 Java 源码和 class 文件。51 查语言注解的全部同名类时仍用原 allScope。用游标遍历可增长列表。119 的 AnnotatedElementsSearch.Parameters 把 approximate 设为 true，限定 PsiClass、PsiParameter、PsiMethod、PsiRecordComponent。142 直接调用 AnnotatedElementsSearcher.execute。
* 该搜索器要求有效的注解类和非空全名，错误时抛 IllegalArgumentException。取短名，经 JavaAnnotationIndex.getAnnotations 在 JavaSourceFilterScope 包裹的全局范围查询 JavaStubIndexKeys.ANNOTATIONS。候选须在 PsiModifierList 上且其父实现限制类型之一。lambda 中 39 的 approximate 成立就直接交出 owner，跳过 58、68、73 的全名或解析等价判断。同短名可以扩大预筛候选，最终仍要查真实注解。
* 搜索回调 43 加入参数所属方法名，86 将未处理的注解类型加入待查类列表，116 加入方法名，157 加入记录组件所在类名。名字集合忽略空引用。该回调总继续。普通类不贡献名字。
* xmlIndex 只依赖配置。将 java 支持下启用且模式非空的位置按 ElementPattern 作键，114 调 PatternValuesIndex.buildStringIndex。按每个根模式用队列遍历 InitialPatternConditionPlus 的子模式及 PatternConditionPlus 的值模式，收取 ValuePatternCondition.getValues 中所有 String。这是可能相关的字符串集合，不限于方法名。最终还需逐个模式 accepts。

## 访问顺序

取首操作数所在顶层代码块，非 PsiCodeBlock 时改用文件。构造 LocalSearchScope，忽略注入 PSI。队列初始只有首项，另建访问过的变量集合。94 **先处理首项注释**。命中后会查询外层变量用法并尝试按注释注册，processCommentInjectionInner 固定返回 false，使队列不开始，即使最终没有生成文件。否则 103、112 检查队列和 myShouldStop，120 removeFirst，138 调 AnnotationUtilEx.visitAnnotatedElements。

ContextComputationProcessor.getTopLevelInjectionTarget 向上跨模板、多项式、括号及三目运算的非条件分支。这里没有检查多项式必须是 PLUS，也不跨强转或赋值。visitAnnotatedElements 从该点逐级向上。普通拼接 considerCalls=false，走到方法调用表达式即停，内层返回 false 也停止当前这次上行。

| 所在位置 | 访问和是否继续 |
|---|---|
| 当前是引用 | 父仍是引用则停止。否则先 visitReference，返回 false 时停止 |
| 当前为注解名值对 | 其祖父为 PsiAnnotation 时 visitAnnotationParameter。省略名字用 value，经名字预筛后解析该名值对的引用，仅方法可进入 process(method,method,-1)。本次上行停止 |
| 父为赋值 | 是右侧或运算符为 PLUSEQ 时，左侧若是引用则返回 visitReference 的结果 |
| 父为模板表达式 | 若处理器为另一个引用，解析为变量则访问变量，再继续向上。处理器为另一个调用时，能解析出方法则查其返回位置 |
| 父为条件表达式、函数式表达式或 return | 是条件本身则停止。函数式表达式取函数接口方法。return 找最近方法或函数式表达式的接口方法。方法存在则调用返回值访问器，名字预筛通过才 process(method,method,-1)，本次上行停止。没有方法时可继续 |
| 父为变量或其他 PsiModifierListOwner | 变量走 visitVariable 并停止，其他直接停止 |
| 父为注解数组或名值对 | 继续 |
| 参数列表且外层为 PsiCall | 519 访问实参，按访客返回值或 considerCalls 决定是否继续。这里访客返回 false |

## 实参和变量传播

visitMethodParameter 取参数列表中表达式的索引。方法调用用引用名，this 用最近类名，super 用该类的父类名，new 用类引用名，枚举常量在 216 先解析方法再取名。名字非空、索引非负且 264 预筛通过才在 271 resolveMethod。索引在形参数量内则 318 处理对应声明，超过数量只在可变参数方法上于 353 处理**最后一个形参和它的索引**。未解析没有名字猜测分支。

visitVariable 对同一个变量只处理一次。先查变量用法，再挑注释锚点。首子节点是注释时优先修饰符列表，缺失取类型元素，其他用变量本身。锚点存在且注释处理返回 false 就设置停止，否则处理变量，方法参数传 null，索引 -1。

DFA 选项 OFF 时 visitVariableUsages 不搜索，visitReference 直接返回 true。否则解析变量类型，类全名恰为 `java.lang.StringTemplate.Processor` 时跳过用法搜索。其余在 58 走 ReferencesSearch.search(variable,searchScope)，只将引用元素为 PsiExpression 的项追加到队尾。若表达式是 += 的左侧，或父为多项式、括号、条件表达式，就把 myUnparsable 置真，之后不复位。

visitReference 还会 resolve。参数的声明范围为方法、父为该方法的参数列表且名字预筛成功时，160 先以实际参数索引 process。168 仍会调用 visitVariable。最终返回停止标记的反值。队列的去重在变量入口，不能提前按引用文本去重。

## 查注解和应用规则

1. processAnnotationInjections 遇方法参数时先用所属方法名做仅注解的预筛。未命中返回 true。其余在 55 调 AnnotationUtilEx.getAnnotationFrom，允许间接注解和继承。字段、局部变量在 18 先查非继承注解，再在 30 检查类型。其他声明在 60 先检查类型，在 82 才查注解。
2. PsiUtilEx.isLanguageAnnotationTarget 接受方法的非空返回类型或变量类型。String 要求 PsiClassType、短名 String 且不带注解的规范名等于 java.lang.String。数组只拆一层再判 String。另外接受 InheritanceUtil.isInheritor 判定的 StringTemplate.Processor。
3. 直接查找用 AnnotationUtil.findAnnotationInHierarchy 或 findAnnotation。缺失才逐个解析已有注解的类型，在注解类上走 findAnnotationInHierarchy。首个命中返回两项，**元注解在前，使用处注解在后**。继承路径将当前和 getSuperAnnotationOwners 各修饰符列表的注解存入 HashSet，按全局 PSI 修改数缓存，不能按声明顺序推定枚举顺序。详见[注解查找](annotation-lookup.md)。
4. value、prefix、suffix 分别按该数组顺序取首个可求值为 String 的属性。11 调 findAttributeValue，21 用 PsiConstantEvaluationHelperImpl [求常量](constant-evaluation.md)。仅非 null 的项写入新建的 java BaseInjection。调用 processInjectionWithContext(...,false) 后固定返回 false。
5. **停止的范围**由 InjectionProcessor.process 的指令确定。2 查注解，5 成功跳 13，返回 false 时 10 写 myShouldStop，随后仍到 13。19 无条件取 java 配置，54 查每个位置，66 对接受该声明的规则调用 processXmlInjections。该方法调用 processInjectionWithContext(injection,true) 启用可编辑设置，返回 !isTerminal()。74 写停止标记、77 退出本轮 XML 循环。BaseInjection 在编译后的值模式为 null 时才是 terminal。此前的停止标记只阻止队列下一次出队，不能删去当前声明上的 XML 检查。

Rust 对照 `76d1a4b` 的 `crates/java/src/resolve/injected.rs`、`crates/java/src/index/mod.rs`。片段解析、普通方法绑定、文件快照分别有入口，当前未找到这两个名字集合与专门的变量传播队列。仍须核对配置来源、注释定位、表达式求值、格式化调用重写和范围实际注册。
