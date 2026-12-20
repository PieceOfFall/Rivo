# Spring 模型选择和配置依赖

同版 IU-263.8311.190。上游 [SpringJavaClassInfo 的两次查询](spring-bean-search.md)均使用这个入口。根据 REA 定位的模型类和平台图算法对照反编译及 JVM 偏移。

## SpringModelUtilsImpl.getPsiClassSpringModel

1. 无效类返回 SpringModel.UNKNOWN。38 的 SpringCommonUtils.isInTestSources 先取原始虚拟文件，缺失时可用不同的 navigationElement 再取，最后经 TestSourcesFilter.isTestSources。它和[字段检查的文件初筛](spring-fields.md)用的对象、API 都不同。测试上下文先在 47 尝试 getSpringTestingModel，非 null 即用。
2. SpringTestContextUtil 认定测试上下文配置类时直接委托。否则模块有效且类为候选才遍历本模块测试模型，使用 byClass 的原始选项调用 doesBeanExist。非空命中集合包装为 CombinedSpringModelImpl，否则给 null。getTestingModels 从 spring.testingAnnotationsProvider 取类型，两个声明以 ContextConfiguration、BootstrapWith 为根，均含测试和子注解。非空白全名才在 moduleScope 查 ContextConfiguration 的 JAM 元素，按其 PSI 取模型，丢弃 UNKNOWN。
3. 67 查 SpringConfiguration.JAM_KEY。命中在 76 先看模块合并模型能否用 byClass 的原始参数找到该类，能则直接用。否则找类所属模块，以空 profile 集和当前测试标志向 SpringLocalModelFactory 要局部注解模型，缺模块或模型为空用 UNKNOWN。
4. 普通类在 86 查原始文件。存在虚拟文件且非 JarFileSystem 时 132 走模块合并模型，模块缺失或释放为 UNKNOWN。其余 126 走项目模型，按 ModuleManager.getModules 取各模块 getAllModelsWithoutDependencies，按 LinkedHashSet 合并，包装时模块为 null。

## 模块的默认选择和失效

* SpringManagerImpl.getCombinedModel 以模块上的 MODULE_COMBINED_MODEL_KEY 包装 getCachedAllModels。后者另用 ALL_MODELS_MODULE_WITH_DEPS，缺失时调用 computeAllModels(SpringModelsCreationContext.create(module))。两份缓存均取各模型的直接 relatedModels 中属于 LocalModel 的配置 PSI，加上[外部模型依赖](spring-bean-search.md)和存在时的 SpringFacet 配置。无依赖版本对释放模块给空，其缓存结果还带调用表达式修改跟踪器。
* computeAllModels 在 19 从本模块无依赖版本开始建 LinkedHashSet。默认两个 loadModels 开关均 false。只有本模块结果为空才在 44 取所依赖模块，55 再取依赖本模块者，两步均执行。前一方向用 ModuleUtilCore.getDependencies，对每个其他模块 createModelsWithoutDependencies 时上下文仍用原模块。反向 collectModulesDependsOn 以对方模块作上下文。任一显式开关打开则在 68 按开关收集相关模块为 HashSet，114 对其他模块取其自己的无依赖版本，不要求当前结果为空。
* 有 facet 且文件集非空时逐个跳过已删除集，调用 SpringCombinedModelFactory.createModel，跳过 null。无 facet 或集合本来为空走 SpringAutoConfiguredModels.getModelsFromProviders，按 spring.autodetected.models 扩展依次调用，结果并入 HashSet。静态声明为 SpringAnnotationConfigApplicationContextSearcher、SpringCloudStreamBinderAutodetectedModelsSearcher、SpringBootBootstrapAutodetectedModelsSearcher 和 SpringBootAutodetectedModelsSearcher。这里的顺序是声明定位，不保证 HashSet 的输出次序。
* 以上均无结果，且当前模块确实无 facet 或无文件集，160 才以自动发现的局部配置补充。非空才包一个 CombinedSpringModelImpl。结果集合只读化后 200 逐模型处理文件集依赖。每个起点有独立候选集合。按依赖文件集找首个非自身且 fileSet 相等的候选，找不到且当前模型有模块则新建、加入候选再递归解析。最终 setDependencies 保存该模型的依赖。

## 文件集与局部模型

* SpringCombinedModelFactory.createModel 在 24、35 分别取 XML 与代码配置。SpringLocalModelUtils 只从有效的 VirtualFile 取对应类型 PSI。一个文件恰有一个顶层类则直接加入，多个顶层类时只加 isConfigurationOrMeta 成立者。对已加入的类递归加入符合该条件的内部类，集合去重。XML 还要经 SpringDomUtils.isSpringXml，筛空返回 null。来自文件集时动态取该集的 activeProfiles，无集合时可用模块配置。
* 仅有 XML 候选时返回 XML 模型或 null。仅有代码配置时 94 建 AnnotationSpringModelImpl 并返回。两类均有时先加非空 XML 模型，再加代码模型，127 建合并模型。两类原始集合均为空时也落到 127，不能把该分支直接当 null。
* SpringLocalModelFactoryImpl.getOrCreateLocalAnnotationModel 在 28、37 排除已释放模块或无效类。54、62 分别用 LOCAL_ANNO_TEST_MODEL_KEY 和 LOCAL_ANNO_MODEL_KEY 在类上缓存，依赖该类与外部模型依赖。69 以 SpringProfileUtils.profilesAsString 得到键的第二部分，去掉 `_DEFAULT_PROFILE_NAME_`，TreeSet 排序去重，多项用逗号加空格连接，零项空串。81 以模块和该串取 ConcurrentFactoryMap。生产时按逗号切分、trim、转不可变集。类型参数、无全名、局部或匿名配置类有错误日志。
* 顺次调用 spring.localModelProducer，取首个非 null。SpringBeanRegistrarModelProducer 先判继承 BeanRegistrarDsl，再判 BeanRegistrar，分别建 KotlinDslRegistrarModel 与 SpringBeanRegistrarModel。SpringBootApplicationLocalModel 的生产器要求 SpringBootApplication.META 的 JAM 键命中。都不满足才用 LocalAnnotationModelImpl。XML 局部模型的依赖另含 XML 文件与自定义 Bean 解析器修改跟踪器。

## 自动发现怎样挑选起始配置

1. getLocalModelCandidates 在 22、33 先加注解配置再加 XML。SpringJamModelImpl.getConfigurations 在 dumb 时返回空，否则按 SpringConfiguration.getAnnotations 逐个在模块及依赖范围查 JAM 类型。要求配置存在包含文件、非测试源且是候选类，用模块 activeProfiles 取局部模型。XML 在相同范围用 DomService.getDomFileCandidates(Beans)，单元测试模式可绕过此处的测试源过滤。转 XmlFile 后用 StandaloneLocalXmlModel.getOrCreate。两路均去 null，再合并进 LinkedHashSet。
2. 候选非空时调用 filterAutoConfiguredModelsSet。getModelsGraph 在空 profile 集下新建 LazyModelDependenciesGraph，覆盖 getNodes 为候选集合。getOut 以 LocalModel.getDependentLocalModels 的每对首项为目标，顺便向入边表加入来源及边描述。getIn 先保证所有候选的出边已处理。这条路径单独构图，没有经同类的 getOrCreateLocalModelDependenciesGraph 缓存。
3. 39 调 GraphAlgorithmsImpl.computeSCCGraph，其 14 构造 DFSTBuilder，无指定入口、不使用身份比较。节点数组来自原迭代序。Tarjan.build 按数组对未访问节点在 67 发起 strongConnect，按出边顺序入帧，首次访问记 index、lowLink 和在栈标志。子帧返回取较小 lowLink，在栈回边用目标 index 更新。根满足 lowLink 等于 index 时在 341 依次弹出到该根。build 在 150 查当前遍历起始节点是否属于此分量，若有则把它交换至首位。按逆分量位置写 T 序号，分量长度表最后反转。getComponents 按长度顺序从 T 序号读取各组。
4. 大于一项的组用 LinkedHashSet 保序。构造分量入边时忽略组内边，跨组入边去重。filterAutoConfiguredModelsSet 在 84 只保留没有入边的分量，在 127 取其非空成员迭代器首项，加入 HashSet。没有按类名或文件名排序。

`crates/inspect/src/spring.rs` 的类与方法引用判断没有同样的上下文选择和配置依赖图。仍需分别查自动发现提供方、配置类上注解搜索、XML 文件判定和局部模型依赖的产生，不能从模块可见的类直接推断活动模型。
