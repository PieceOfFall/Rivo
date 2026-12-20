# SpringAutowiredFieldsWarningInspection

IU-263.8311.190。`intellij.spring.core.analysis.jvm.xml` 的 UAST localInspection，默认启用，WEAK WARNING。REA 清单内的 Spring、Java、平台 JAR，Fernflower 和 javap。沿用[检查选择](local-tools.md)、[访问器运行](local-visitors.md)与[描述符转换](local-highlight.md)。

## 何时访问一个类

* isAvailableForFile 在 9 查 ProjectRootsUtil.isInTestSource。取该文件自身的 virtualFile，非 null 才查项目索引 isInTestSourceContent，测试源被拒。SpringUastInspectionBase.isDumbAware 为 false。buildVisitor 用 holder.file 在 11 找模块，14 调覆写，要求模块存在且 [Spring 至少 4.3](spring-library.md)。失败返回 EMPTY_VISITOR，33 调父类构造真实访问器。
* AbstractBaseUastLocalInspectionTool 无参构造提示 UFile、UClass、UField、UMethod、UParameter。32 调 UastHintedVisitorAdapter.create 三参数重载，缺省参数掩码 8 将 directOnly 设为 true。没有语言插件返回空访问器，单提示用 Simple 适配器，此处用多提示适配器。提示的 PSI 来源类型由插件提供。visitElement 调父方法后用 convertElementWithParent 转换，只对 sourcePsi 与输入同一的非空结果调用 accept。非递归 visitClass 调 checkClass，用返回数组逐项向外层 holder 登记，null 或空数组无条目，返回 true。
* checkClass 在 17 取 UClass.javaPsi，25 取 sourcePsi。无源返回 EMPTY_ARRAY。43 保存源文件，52 在 **Java PSI 类**上判[组件语义](spring-stereotypes.md)，失败为空。64 重新以**源元素**找模块，71 用它取注解集。文件模块、源元素模块、Java 类所在模块的调用点需要保留。

## SpringAutowireUtil.getAutowiredAnnotations

模块缺失仅返回内置列表。模块存在则存入模块 CachedValue，`lambda$getAutowiredAnnotations$0` 在 4 创建 LinkedHashSet，12 内置、20 和 23 元注解、30 判定是否使用后处理器、38 和 41 添加配置来源。60、72 依赖 UastModificationTracker 和 JavaLibraryModificationTracker。

1. 内置顺序为 `org.springframework.beans.factory.annotation.Autowired`、`javax.inject.Inject`、`jakarta.inject.Inject`、`javax.annotation.Resource`、`jakarta.annotation.Resource`。
2. 元注解只对 Autowired 调 MetaAnnotationUtil.getAnnotationNamesWithChildren，includeTests=false。模块上的 ConcurrentFactoryMap 以名称和 includeTests 成对为键，依赖 OuterModelsModificationTrackerManager 的 tracker 和 JavaLibraryModificationTracker。30 在 moduleWithDependenciesAndLibrariesScope 找根，未命中、非注解或无文件为空。根在库中则 109 先查库注解集合，这层按名称缓存，依赖 JavaLibraryModificationTracker，在 moduleWithLibrariesScope 重找根，并在与项目 librariesScope 的交集中递归。随后 121 以库集合为种子，源码根则 134 以自身为种子，继续在源范围递归。
3. 源范围是模块及依赖、productionScope 和注解候选文件范围的交集。最后一项用 UastModificationTracker 缓存。Java 文件通过 [SUPER_CLASSES](stub-index-keys.md) 的短名 Annotation 取包含文件。其他语言先在全项目找 `java.lang.annotation.Annotation` 的各声明，再用 DirectClassInheritorsSearch 在模块依赖内搜索，明确排除 JavaLanguage。逐项检查取消，收非空虚拟文件，用 filesWithLibrariesScope 与 Java 文件范围合并。
4. findAnnotationTypesWithChildren 对 EMPTY_SCOPE 保留种子。否则以类全名为哈希和等价依据，先加入种子，再递归未见子类。getChildren 要能以 ANNOTATION_TYPE 或 TYPE 为目标且类型有全名。AnnotatedElementsSearch.searchPsiClasses 逐项检查取消，只加注解类。最终 toNames 去掉 null 全名，排序后返回。与[从使用处反向查根](spring-stereotypes.md)的栈和缓存分开。
5. isUsingAutowiredPostProcessor 在含测试的 moduleRuntimeScope 中向 DomService 取 Beans 文件候选，空即 false。用 `AutowiredAnnotationBeanPostProcessor` 短名，CacheManager.processFilesWithWord 在仅这些候选文件的 filesWithLibrariesScope，掩码 255、区分大小写，FindFirstProcessor 找到才继续。此处仅是预筛。
6. getCustomAnnotationsFromPostProcessors 用 SpringCommonUtils.findLibraryClass 查 `org.springframework.beans.factory.annotation.AutowiredAnnotationBeanPostProcessor`。模块无效或找不到为空。这个查找用**不含测试**的 moduleRuntimeScope，在 smart mode 读操作中找类，模块按全名缓存，JavaLibraryModificationTracker 失效。对模块合并模型用 byClass 加 withInheritors 查询，未加 effectiveBeanTypes。只对指针指向的 SpringBean 读属性。SpringPropertyUtils.findPropertyByName 还要求 Bean 有效。`autowiredAnnotationType` 读 valueAsString，`autowiredAnnotationTypes` 要 SpringProperty，依次读 list、set、array 的 SpringValue.stringValue。排除 null、空、全空白，按原字符串加入 HashSet。这批内部无排序承诺。

## 字段列表及整类出口

* 80 调 getAutowiredFields。35 用 Java PSI 类 getFields，65 对**每个字段**按集合顺序取注解全名。98、111 跳过两种 Resource。131 以单个名称调用 [AnnotationUtil.findAnnotation](annotation-lookup.md)。命中后 146 用 UastContextKt.toUElement 转换，取其 sourcePsi。159、165、180 保存字段、注解和可空源元素的智能指针。缺少源仍会加入候选表。没有在这里按 static、final、字段名字或候选个数退出，也没有遇首个注解就跳到下个字段。
* 87 表非空才在 97、100 取 SpringJavaClassInfo 并 resolve。107 枚举 [getStereotypeMappedBeans](spring-bean-search.md) 结果。141 取任一 JamSpringBeanPointer 的 SpringBean 为 ContextJavaBean 或子类，立即对全类返回 EMPTY_ARRAY。该条件与在源码查找任意带 Bean 注解的方法有不同的检索对象。
* 167 以源文件和原 isOnTheFly 创建临时 ProblemsHolder。220 重取各候选的源注解，空或指针失效单独跳过。242 以源注解语言取 spring.quickFixService，缺失只给空修复。268 向提供方传 Java 类、当前一项、全部候选和完整注解集合。302 取 SpringBundle 的 `field.injection.is.not.recommended`，英文为 `Field injection is not recommended`。307 在**源注解**上登记，315 取结果数组交给外层访问器。
* JavaSpringQuickFixProvider 进入 JavaConstructorInjectionQuickFixFactory.createFixes，空字段无修复，否则创建单项修复，候选更多时再创建全部修复。唯一构造器仅排除 LightElement，其他情况取首个非 LightElement 且 AnnotationUtil.isAnnotated(annotations, 0) 的构造器。有目标则 AddParameterQuickFix，否则 CreateAutowiredConstructorQuickFix。Kotlin 提供方对目标字段不能全部恢复时为空，全部恢复且数量更多才增加整组项。修复列表为空没有拦截登记。本入口不执行修复。

## 对照范围

`crates/inspect/src/spring.rs::inspect` 按声明顺序先循环使用处注解，用 resolved、autowire、is_candidate 和 component 判断，在版本及源路径门槛内对非方法且非两种 Resource 的成员发建议。这里的静态成员规则另有消息。未见完整的模块注解集、后处理器、JAM 指针类型排除和上述嵌套次序。尚需沿 UAST 插件转换、XML 索引、扩展条件和 Bean 来源继续核对。未验证实际响应。
