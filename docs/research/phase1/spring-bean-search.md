# Spring 类与 Bean 如何对应

IU-263.8311.190 的 SpringJavaClassInfo、SpringModelSearchers、ModelTraverse、显式定义收集器及本地模型。依据对应 class 的 REA 记录、反编译和 JVM 指令。上游是[字段注入检查](spring-fields.md)，还有共享这个查询的其他规则。这里记录进入 Bean 模型后的控制流。

## 两次查找

* getSpringJavaClassInfo 在 18 用 ConcurrencyUtil.computeIfAbsent 在 Java 类上放 SPRING_JAVA_CLASS_INFO 的 CachedValue，返回包装对象。resolve 读该值。`lambda$createCachedValue$0` 在 4 取[类对应的模型](spring-model-selection.md)，9、12、15 调 byClass、withInheritors、effectiveBeanTypes，21 用 doesBeanExist 确定 MappedBeanInfo.myMapped。37 的 getMappedDependencies 是外部模型依赖加 XML 语言的 PSI 变动。SpringModificationTrackersManagerImpl.getOuterModelsDependencies 含外层模型、profiles、多上下文、Java 库、项目所有 Spring facet 和 DumbService 修改跟踪器。
* getStereotypeMappedBeans 在 myMapped 为假时直接空列表。为真则 23 读另一个 CachedValue，33 按 JamSpringBeanPointer 类型筛选。`MappedBeanInfo.lambda$new$1` 在 4 重取模型、9 至 15 重建参数、21 调 findBeans。至多一项用 Set.copyOf，更多项转 LinkedHashSet。61 的 getBeanDependencies 收外部模型依赖，另用 traverseModelPreventingRecursion 含起始模型遍历 LocalModel.traverseConfigDependencies 收配置文件。相同父模型递归被阻止时以 true 继续。局部成员映射是另一份延迟值，本查询没有直接读取它。
* SpringModelSearchParameters.byClass 先确保 PSI 有效，构建 PsiClassImmutableSearchParams。BeanClass 用元素工厂和 raw substitutor 建类型。选项位 1 由[候选类条件](spring-stereotypes.md)决定，2 为含继承，4 为有效类型，8 为搜索库。类、所在文件或虚拟文件缺失时允许搜库。文件在 projectScope 外也允许。其余须模块、全名可用且类名以非 Spring 库配置的某个扫描包字符串开头，且满足组件条件或 isScannable。扫描包集合依赖 JavaLibraryModificationTracker。匿名类及缺少全名的异常输入另有日志检查。ImmutableSearchParams.equals 比较选项和类型标识，类版本的标识为全名，hash 按标识哈希乘 31 加选项。

## ModelTraverse 有两种顺序

| 调用 | 下游 |
|---|---|
| doesBeanExist → containsBean | 19 不可搜直接 false。38 以继承 FindFirstProcessor 的 DoesBeanExistTraverse 调 traverseModelBreadthFirst。43 读取 isFound |
| findBeans，按类 | 20 不可搜直接空表。55 用 ExplicitRedefinitionAwareBeansCollector 调 traverseModel，visitParentModel=true。60 取处理后的结果再 List.copyOf |

两者都用 HashSet 去重，首次到访检查取消。Direction 的实际枚举映射已核 `ModelTraverse$WhenMappings`。STOP 返回 false，PROCEED 略过子模型，TRAVERSE 展开依赖。不能把函数名直接当作遍历顺序。

1. 存在性路径在 37 入队 Model(root)，49 从头取出。遇未访问 Model，先标记再调该模型 traverseByClass。TRAVERSE 在 235 将 ModelDependencies 追加到队尾。遇 ModelDependencies 在 73 按 getRelatedModels 的迭代次序取未访模型，在 131 逐个 **addFirst**。同一父的多个新子节点因而按相反顺序出队，重复入队的节点在处理时再去重。找到指针可早停。
2. 收集路径先 visitModel(parent)，再按 getRelatedModels 原顺序逐个处理，TRAVERSE 当场递归其子树。已访节点等价于 PROCEED。起始模型给 PROCEED 则直接成功。AbstractProcessableModel 的默认实现只按 canSearch 选择 TRAVERSE 或 PROCEED，具体模型负责匹配。

## 局部匹配及缓存

* CacheableCommonSpringModel.traverseByClass 不可搜时 PROCEED，否则本地 processor 要停止给 STOP，继续给 TRAVERSE。LocalAnnotationModel 在库中且参数不搜库也给 PROCEED。LocalXmlModelImpl 还要 DOM 根存在且激活，profile 非空且非测试默认时对根及上级 Beans 逐层 matches。XML 入口走 LocalXmlModelIndexProcessor.processByClass，参数包含 activeProfiles、模块和 onlyPlainBeans=false。
* 模块缺失直接 doProcessLocalBeansByClass。否则延迟构造 LocalBeansByClassCachingProcessor 的 CachedValue，基类依赖 EVER_CHANGED。LocalAnnotationModel 对库配置改为 JavaLibraryModificationTracker，其余用外部模型依赖和直接父类型的非 ClsFileImpl 文件。处理器仍以 doProcessLocalBeansByClass 实现扫描。有效类型位为真时逐指针逐有效类型，假时只读 getSpringBean().getBeanType()。类型非空且 searchType.isAssignableFrom(beanType) 才调用处理器。处理器返回 false 立即结束，命中多个有效类型可能向收集器传入同一指针多次。
* SpringCachingProcessor 分开存全部结果和首个结果，两个 SpringSizeLimitedCache 的容量均读 `idea.spring.model.processing.cache.size`，默认 42。getCachedValue 加锁 getAndMoveToLast。缺失时锁外计算，再加锁，达到限制先 removeFirst，移除值为空还会清空整表，然后 putAndMoveToLast。无第二次命中复查。参数实现 Immutable 才在 getPointers 或 getFirstBeanPointer 中用缓存，首项缺失也用 Ref 装箱。
* process 在 12 对 FindFirstProcessor 查看全部缓存，尚无值才在 20 取单个首项、29 对它筛 profile。首项不在激活集合时这条分支不回头找同一模型的第二项。其他情况 35 取全部，71 逐个筛 profile 并处理。空指针跳过，空 profile 集直达处理器，否则 SpringProfileUtils.isInActiveProfiles 还把唯一 `_DEFAULT_TEST_PROFILE_NAME_` 当无约束。不是所有上游都会留下未激活的指针，注解模型还会预筛。

## 局部注解模型到显式定义

* LocalAnnotationModel.getLocalBeans 在 14 取类的 Bean，优先 JAM 父键首项。缺失且是非接口、非抽象、合法候选时建 CustomSpringComponent。按类缓存，库以 Java 库失效，源码按全局 PSI 修改失效。37 追加按激活条件过滤的 ContextJavaBean。类构造时建立的这项延迟值用 getAnnotatedMembersList 的掩码 10，即方法位 2 和继承位 8，取 getAllMethods，跳过所属类全名为 java.lang.Object 的成员。逐个查 ContextJavaBean.BEAN_JAM_KEY，含直接的非构造 `@Bean` 方法和未直接带该注解的组合注解方法，CustomContextJavaBean 继承 ContextJavaBean。库依赖 Java 库变动，源码依赖当前配置文件和有效 Bean 的包含文件。
* 47 经 BeanServiceImpl.mapSpringBeans 跳过无效对象，空或单项专门处理，多个按 LinkedHashSet 保序去重。createSpringBeanPointer 按 DOM 的 SpringBean、其他 DOM、JamPsiMemberSpringBean、CustomBean、SpringBeanBasedOnPsi 区分，未知实现抛 AssertionError。JAM 对应 JamSpringBeanPointerImpl。名称来自 getBeanName，有效时目标 PSI 取 getIdentifyingPsiElement，Bean 类从 getBeanType 推出，equals 对比底层 Bean。
* SpringBaseBeanPointer.getEffectiveBeanTypes 通过 BeanServiceImpl 的项目级 ConcurrentFactoryMap 按 Bean 查询。依赖 UAST、Java 库、profiles、多上下文与全部 Spring facet。computeEffectiveBeanTypes 用 LinkedHashSet 先收非空 beanType，再逐个调用 [spring.effective.types.provider](spring-effective-types.md)，遇返回 false 停止，合入已收集的非空类型并 List.copyOf。该声明表有 factory、objectFactory、AOP、Redis 与 beanFactoryAware 五处，factory 标 first，beanFactoryAware 标 last。
* ExplicitRedefinitionAwareBeansCollector.process 每项检查取消，名字缺失用空串，按 LinkedHashMap 和 SmartList 分组，始终继续。getResult 先看每个名字。单项照收。多项 179、188 按 beanClass 全名再分组，缺类或全名仍为空串。同名同类型组若多项，466 取 getPsiElement 非 null 且 isPhysical 的所有项。一个都没有才保留原组。最终按组顺序平铺到 LinkedHashSet。只有这个结果中的 JAM 指针才参与字段检查的 ContextJavaBean 判定。

`crates/inspect/src/spring.rs` 的 mapped_in_java、is_managed 对类名引用、Bean 方法和父类有单独判断。建议分支没有建立这两个阶段的模型查询。待查各自动模型的构造、有效类型的外部依赖、XML 索引、profile 表达式和模型依赖。没有推断当前项目实际选中的 Bean。
