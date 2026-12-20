# Java 拼接锚点和注入注册

IU-263.8311.190。在[宿主扩展表](injector-host-types.md)中 JavaConcatenationToInjectorAdapter 声明 first，LanguageInjectionPerformerAdapter 声明 last。后者调用的[Java 执行器](injection-performers.md)也使用相同的锚点计算，但没有进入前者的整套拼接缓存。总体枚举和结果停止条件见[查找](injection-lookup.md)。

## 从一个节点取操作数

JavaConcatenationToInjectorAdapter.computeAnchorAndOperands 从原 context 开始。

* 模板中的 PsiFragment 直接取父模板作锚点，33 取父节点所有 children，41 返回。
* 其余向上检查父节点。57 允许运算符 PLUS 的多项式，83 允许 PLUSEQ 赋值，109 允许条件表达式中的非条件分支。强转和括号也向上。没有在这一步求值判断加法是否是字符串连接。
* 停止时若最上层元素为多项式，用它作锚点，155 取所有 operands。赋值表达式用赋值作锚点，179 取右侧作为唯一操作数，缺右侧用赋值自身。其他情况**回到初始 context** 作为锚点和唯一操作数。单纯向上越过括号或强转并不保证最终锚点是那个父节点。

## 两种缓存

ConcatenationInjectorManager.BaseConcatenation2InjectorAdapter.getLanguagesToInject 在没有 concatenationAwareInjector 扩展时直接退出。取注册器对应的宿主文件，56 读 PSI 全局修改数，65 算锚点。95 从锚点读取 NO_CONCAT_INJECTION_TIMESTAMP。

| 条件 | 处理 |
|---|---|
| 操作数为空，或命中无结果的时间戳 | 本次结果为空。124 先将保存的 Integer 转 long 再和当前计数比较 |
| 其他 | 142 在锚点取 INJECTED_PSI_IN_CONCATENATION，164 用**原 context** 作参数。没有结果或 181 的 isValid 失败，194 直接调 doCompute |
| 结果存在 | 210 逐个追加文件和引用对。仅当原参数缓存对象为空时，234–274 创建依赖项目 ConcatenationInjectorManager 的参数缓存，预填本次结果并放回锚点。284–298 清除旧的无结果时间戳也在此分支内 |
| 结果为空 | 311–325 清除存在的正缓存，337 将修改数缩为 int，341 写无结果时间戳 |

InjectionResult.isValid 依次核实文件和引用 Place 是否有效。这里的调用与单独比较文件修改戳的 isModCountUpToDate 分开。参数缓存重算从传入节点重新取文件、工程和锚点，空操作数或 doCompute 无结果时不给缓存结果。项目服务监听项目扩展变化和 ANY_PSI_CHANGE_TOPIC.beforePsiChanged，后者没有用 isPhysical 过滤，两者都会增加服务修改数。

## 拼接扩展停止条件

doCompute 在 47 创建单个内部 InjectionRegistrarImpl，59 取项目扩展，96 调一个注入器，103 读 getInjectedResult。只要文件和引用列表中任一已建立，110–113 即退出。两者均未建立才在 116 回到迭代器。不能把 XML 扫描顺序当作已加载的运行顺序。

* GrConcatenationAwareInjector 先要求有操作数且首项所在文件为 GroovyFileBase。
* OrderByInJavaInjector 取首项的 CompletionUtil.getOriginalOrSelf。Holder 静态初始化要求字面量文本长度大于 1，27、30 取 JpaAnnotationConstants.ORDER_BY_ANNO.all()（静态初始化 409–415 从 javax.persistence.OrderBy 构造，JavaeeClass.all 依次返回 javax 和 jakarta 版本），38 匹配 value 注解参数，53 要求在 PsiMember 中并保存成员。随后只保留 PsiLiteralExpression 且 getValue 是 String 的操作数。非空时在原首项写 QlFile.PERSISTENCE_MODEL_KEY 对应的 JpaScopeModel，开始 JPQL。首个有效操作数前缀为 `select o from a b order by `，其余无前缀。getTrimmedRange 去掉两端各一个字符再 trim，用原文从 1 起找结果的首个位置作为起点，终点仍是原文长度减一。最后 doneInjecting。
* Java 的 ConcatenationInjector 用 PsiUtilEx.isStringOrCharacterLiteral 检查 PsiLiteralExpression 首子节点的 token 是否在 ElementType.TEXT_LITERALS 中，另接收 PsiFragment。只有至少一个满足时才继续。文件取 operands[0] 所在文件，按各合格项顺序查临时语言，首个非空即停。若其 getLanguage 成功，取临时支持，建立 ID 为 java 的 BaseInjection，只写临时语言 ID，调 processInjectionWithContext(...,false)，再给返回的每个宿主和语言写临时标志。否则取 java 支持执行 processInjections。两者的注册回调写入临时信息、frankensteinInjection 和支持信息。

## 从 ID 到结果

InjectedLanguage.create 只在 ID 为 null 时返回 null。空前后缀参数分别转空字符串。findLanguageById 排除空 ID，在类锁下以注册语言数量检测弱值表是否需重建。initLanguageCache 循环到注册数量稳定，44 调 LanguageUtil.isInjectableLanguage，排除 ANY 和 ID 以 $ 开头的语言。InjectableLanguage 直接接受，其他要求既非模板也非依赖语言且有解析定义。60 存原 ID，70、90 存与原 ID 不同的 Locale.ROOT 小写键，查询直接按传入键 get。

InjectorUtils.getLanguageByString 在此查找失败后依次尝试 ReferenceInjector.findById().toLanguage、按扩展名查 LanguageFileType、按注册顺序用文件名为原 ID 和 `textmate.` 加 ID 的两个 LightVirtualFile 试配同时实现 FileTypeIdentifiableByVirtualFile 的语言文件类型。JavaInjectionPerformer 直接读包装的 getLanguage，没有隐式执行整条回退。

InjectorUtils.registerInjection 的五参数版本在语言为空时退出。否则取 ParserDefinition 和按语言 ID 的 ReferenceInjector。

1. 无解析定义但有引用注入器时，73 只检查一次 hasNext，137 只向注入引用路径传入第一段。没有普通分支的宿主文件同一性检查和 customize 回调。InjectionRegistrarImpl.injectReference 再检查不得有解析定义、必须存在引用注入器，违反抛 IllegalArgumentException。未清理过的注册器先清再抛 IllegalStateException。成功则记语言和线程，addPlace 后取首项 createShred，保存引用注入器与单段 Place，清注册器。
2. 其他情况遍历列表，仅保留 getContainingFile 与给定文件同一且 isValidHost 的宿主。首个有效段决定如何开始。若语言 ID 与段 ID 忽略大小写仍不同，256 传入小写段 ID 作为扩展名，否则 267 用单参数版本。291 逐段 addPlace。
3. 回调存在就会在 308 执行，哪怕没有有效段。只有实际开始后才在 319 doneInjecting，进入[文件构造](injected-file-creation.md)。注册函数没有返回文件数量的保证。

Rust 对照 `76d1a4b` 的 `crates/java/src/resolve/injected.rs`。片段包装和 Offsets 可定位经过拼接的范围，尚未见与此处按表达式锚点保存正负结果、按语言选择文件或引用对应的注册流程。待继续展开 Java 规则的注解、方法上下文、配置、操作数求值和格式串。
