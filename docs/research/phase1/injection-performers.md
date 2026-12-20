# 按语言选择注入配置及执行器

IU-263.8311.190。[宿主表](injector-host-types.md)中的 LanguageInjectionPerformerAdapter 接受 PsiElement。本节沿 getLanguagesToInject，区分语言键、规则和最终数据。JVM 偏移按各自方法计算。插件 XML 只能确定声明，启用情况和工程状态会影响实际调用。

## 语言键与元语言

1. 入口 22 读取 DumbService.isDumb，27 取上下文节点语言。42 和 127 分别查询 contributor 和 performer 的 allForLanguageOrAny。LanguageExtension 先从节点语言沿 baseLanguage 到 null 累加每级 forKey 的扩展。若最初语言不是 ANY，才在 38、41 追加 ANY 的完整列表。
2. 每级 buildExtensions 的 19 调 LanguageUtil.matchingMetaLanguages。已缓存则直接用。元语言扩展未注册或入参本身为元语言时为空。否则收集 matchesLanguage 成功的元语言。UastMetaLanguage 使用 UastMetaLanguageKt.getUastMetaLanguages，经 UastLanguagePlugin.EP.computeIfAbsent 缓存 lazySequence 中所有实现的语言集合。JavaUastLanguagePlugin.getLanguage 返回 JavaLanguage.INSTANCE。
3. 有匹配的元语言时，68 放入当前键，112 放入匹配键，124 **一次**构造列表。KeyedExtensionCollector.buildExtensions(Set) 先加显式注册，再按扩展点列表顺序逐个筛键。因此 JAVA 与 UAST 声明可交错。读取键的 IllegalStateException 记录错误并略过。实例化时 ProcessCanceledException 重抛，ExtensionNotApplicableException 返回空，LinkageError 或其他 Exception 记录错误并返回空。空实例不入列表。
4. allForLanguage 用语言用户数据和 putUserDataIfAbsent。LanguageExtension.invalidateCacheForExtension 按键找语言，清理该语言、传递方言及其匹配元语言。若本身是元语言，还清理它匹配的语言及方言。单语言清理单项、全量、带默认值三个缓存和父类按键缓存。

## 第一个非空配置

适配器在 75–89 仅对 contributor 做 dumb 模式筛选，92 调 getInjection，101 非空则结束选择。没有配置直接返回。后续 performer 没处理成功也不会回到下一个 contributor。

| 此构建的声明 | 条件或下游 |
|---|---|
| JAVA 的 SpringElContextInjector | 同时是 PsiLiteralExpression 和 PsiLanguageInjectionHost，工程有 Spring 库。34 取 SpringElInjectionContext 提供器，44、53 只读**第一项**。67 检查兼容性，70 失败直达 90，无回边。成功才用 SpringELLanguage、空前后缀、java 支持 ID |
| UAST | AopLanguageInjectionContributor、HibernateSqlAnnotationsLanguageInjector、RestAssuredBodyLanguageInjector、MockServerBodyLanguageInjector、QsHqlLanguageInjectorContributor、SpringWebTestClientBodyLanguageInjector。还须满足各自工程和上下文条件 |
| 空语言键的 TemporaryPlacesInjector | 有效宿主，临时位置注册表返回能解析为语言的 InjectedLanguage，保留前后缀和临时支持 ID。声明在 CommentLanguageInjector 前 |
| 空键的 CommentLanguageInjector | 有效、非注释的注入宿主，见下文。声明在 Default 前 |
| 空键的 CronLanguageInjector | 非默认工程，CronUtilsKt 能提供 CronExpressionProvider 且 isCronLanguageInjection 为真，取 CronExpLanguage、空前后缀和提供器支持 ID |
| 空键的 DefaultLanguageInjector | 声明 last。依次查支持扩展，要求宿主有效、适用、useDefaultInjector(host)，按支持 ID 遍历工程配置，返回首个 acceptsPsiElement 为真的规则 |

TemporaryPlacesRegistry.getLanguageFor 先取 CompletionUtilCoreImpl.getOriginalElement，缺失用入参。getInjectionPlacesSafe 按 PSI 修改计数复用注册表，计数变化时剔除无效虚拟文件。智能指针取不到元素时，以指针范围和文件重新定位宿主，缺范围、文件或新宿主则删除，成功恢复临时标记并新建指针。仍有元素但不再是有效宿主则清标记并删除。有效则重写标记。先从选定宿主读取 TEMPORARY_INJECTED_LANGUAGE，缺失再用 FORCE_INJECTED_COPY_ELEMENT_KEY 指向的原宿主。

注释规则按 InjectorUtils.getActiveInjectionSupports 的 EP 列表查找。只要有适用的支持，就设置 applicableFound。只有 useDefaultCommentInjector 才调用其 findCommentInjection。规则无位置约束直接兼容，有限制还要 acceptsPsiElement。没有任何适用支持才用 ID 为 comment 的通用查找。JavaLanguageInjectionSupport 只接受 PsiLiteralExpression 和 PsiFragment，继承 AbstractLanguageInjectionSupport 的 useDefaultInjector=false、useDefaultCommentInjector=true。原文件是 PsiCompiledFile 时其 findCommentInjection 直接返回空，否则交给父类。

## 处理、回退和支持信息

适配器第二轮在 166 累计是否已有主执行器，187 调 performInjection，192 返回 true 时停止。只要调用过一个主执行器，即使它返回 false，也不能在 230 执行默认注入。只有没调用过主执行器且无人处理时才走此处。204 能取到 FallbackInjectionPerformer 时，241 总会再调用 registerSupportIfNone。

JavaInjectionPerformer.isPrimary 返回 true。它用 JavaConcatenationToInjectorAdapter.computeAnchorAndOperands。76 操作数为空、113 语言包装为空、127 语言解析失败时返回 false。160 取不含末项的切片。前面每个实现 PsiLanguageInjectionHost 的操作数才会取得当前前缀，后缀为空，成功构造包装后清前缀。末项单独构造包装，只有末项本身是宿主才加入，并带剩余前缀和最终后缀。不会把后缀补到前一个宿主。范围由 ElementManipulators.getValueTextRange 提供。369 调注册函数，支持存在则通过回调登记，不启用设置编辑。373 直接返回 true，未检查生成文件数。

DefaultLanguageInjectionPerformer 要求有效宿主且 FallbackInjectorSuppressorKt.isSuppressedFor 为假。按上下文语言 allForLanguage 查询抑制器，任一匹配即抑制。JavaFallbackInjectorSuppressor 声明在 intellij.java.frontend.split，条件为 JavaLanguage.INSTANCE 且是注入宿主，须区分实际是否加载该前端模块。能取到语言和 manipulator 时用 getRangeInElement 注册一项并返回 true。缺少任一条件时只对 BaseInjection 试 registerInjectionSimple，使用规则 getInjectedArea 的所有范围，返回范围是否非空。

registerSupportIfNone 先查上下文的 INJECTOR_SUPPORT。缺失时按支持 ID 解析，temp 直接创建 TemporaryLanguageInjectionSupport，其余取扩展中 ID 相同的第一项。语言解析成功后以 settingsAvailable=false 写支持。InjectedLanguageUtil.putInjectedFileUserData 只在已有缓存的注入文件上写入。按模板语言文件和节点范围取窗口，过滤实际语言等于替换后语言的 PSI，按宿主文本长度取最大，比较器使用 nullsLast。这里不会补建文件。

Rust 对照 `76d1a4b` 的 `crates/java/src/resolve/injected.rs` 中 snippet_view、snippet_uses 和 snippet_targets 处理片段。尚未在该层看到上述 Java、UAST、ANY 的扩展合并和两轮分派。各框架内部、注释语法和 IntelliLang 配置仍要追到具体判断。
