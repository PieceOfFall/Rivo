# 各种方法处理器接收什么、何时停止

IU-263.8311.190。承接[调用入口](java-method-lookup.md)，经过 `MethodResolverProcessor → MethodCandidatesProcessor → MethodsProcessor → ConflictFilterProcessor → FilterScopeProcessor`。以下数字均为方法内字节偏移。

## 声明过滤和事件派发

* MethodsProcessor 使用 METHOD 过滤器，ElementClassHint 只接受 METHOD，名称由 NameHint 提供。`ConflictFilterProcessor.execute` 对已有缓存且长度一、36 的 stopAtFoundResult 为真直接 false，默认条件为可访问。否则有名字时 60 先经 PsiUtil.checkName，不匹配跳过并继续。FilterScopeProcessor 按过滤器决定是否转发或 add，本链无转发处理器，从 ResolveState 读替换。
* 事件必须按实际虚方法派发。`MethodResolverProcessor.handleEvent` 在 CHANGE_LEVEL 且已有 `myHasAccessibleStaticCorrectCandidate` 时，25 置 `myStopAcceptingCandidates`。31 经父类进入 `MethodsProcessor.handleEvent`。后者 11 调 JavaScopeProcessorEvent.isEnteringStaticScope，START_STATIC 或 EXIT_LEVEL 离开一个 static 的修饰列表拥有者时，19 锁定静态标记。否则 SET_CURRENT_FILE_CONTEXT 在 40 替换文件上下文。43 返回，无向上传递。因此不能套用更上层 ConflictFilterProcessor.handleEvent 在换层时调用 getResult 的实现。停止标记生效后**下一次** execute 直接 false。
* `MethodCandidatesProcessor.add` 只接方法，初始 staticProblem 为当前静态环境且方法不是 static。`addMethod` 46 先把声明类、修饰列表、place、accessClass、文件上下文和 placeFile 交 JavaResolveUtil.isAccessible，54 再排除 isShadowed，结果存于局部槽 4。不可访问的候选仍可能入表。
* 72 的 isAccepted 对普通调用排除构造并核对名字。构造模式要求方法是构造器。accessClass 为空时接受，非匿名时要求它与方法所属类等价，匿名时要求非空所属类 equals 匿名类直接父类。

## 接口静态方法的三个标记

1. `isInterfaceStaticMethodAccessibleThroughInheritance` 要求方法 static、当前文件上下文不是静态导入、place 为没有限定表达式的方法调用，声明类是接口。`addMethod` 的 80–95 在此条件成立且 `ImportsUtil.hasStaticImportOn(place,method,true)` 时跳过该入口，留给静态导入路径。后者要求 Java 文件及导入列表，合并隐式静态导入和显式静态导入，目标类按对象同一比较。单名方法还要本类查得到同名方法，允许按需时星号也可命中。
2. `isShadowed` 的 13、16 要求当前上下文**是**静态导入。再找结果中另一个可访问、来源非静态导入的方法，99 调上面的接口辅助方法。但该辅助方法的 21、24、27 又读取处理器的**当前**上下文，若为静态导入即 false。上下文保持不变时两条件互斥。不能把已有结果的来源替换成当前字段来推导遮蔽。
3. 对尚无静态问题的 static 接口方法，若访问类不是类型参数且与声明类不等价，169 分两支。访问类非空在 173 改槽 3 的 staticProblem，访问类为空在 178 改槽 5 的 problematicInterfaceStaticMethod。236–255 累积换层停止依据，只读旧值、槽 4 为真、槽 5 为假，未读槽 3。因此字段名里的 staticCorrect 不能当作完整公式。

## 候选记录和结果

* 188、191 先加固定形式。处理器允许变长、声明是 varargs 且调用处语言至少 8，228、231 再加变长形式。解析处理器允许，普通枚举默认关闭，其他调用者可覆盖。没有方法类型形参就传 EMPTY_ARRAY，有形参才传处理器记录的显式实参，未提供可为 null。VarargsAwareMethodCandidateInfo 传入的是可访问的反值作为 accessProblem，保留上下文、语言级别、实参列表和变长标志。
* `getArgumentTypes` 第一次按表达式列表取类型。22 检查 overload 状态，处在重载检查中 29 直接返回，不写对象字段。否则 32 缓存。已有值或没有实参列表直接读字段。
* `ConflictFilterProcessor.add` 每次清掉缓存再追加。`getResult` 在无缓存且列表非空时按顺序把**原列表**交给各 resolver。51 返回具体候选则 64、72 清表留该项并停止。返回 null 时保留 resolver 已经对列表做的修改。92 用当前列表转数组并缓存，包括空数组。`getCandidates` 非空时复制成 CandidateInfo 数组。
* `DuplicateConflictResolver` 单项直接返回。方法候选在 90、93 用 getSubstitutor(false) 后的签名作键，其他用 PsiUtilCore.getName。每键只记首项。136 判唯一键才交给上层压成一项，否则 166 返回 null，原列表中的重复项仍在。它没有逐键重建结果列表。
* 真正的重载解析另由 `JavaMethodsConflictResolver` 修改集合。需要单独追踪访问、同签名、参数数目、潜在兼容、适用等级和更具体判定。

`76d1a4b` 的 `crates/java/src/resolve/recovery.rs::method_candidates` 从 binding.ambiguous 再过滤方法、覆写关系和上下文替换，供 `navigation/java_doc/candidates.rs` 使用。对文档候选复核时要先查调用方究竟要枚举、重载布尔值、解析集合还是唯一结果，不能把重复消解和合法调用选择等同。
