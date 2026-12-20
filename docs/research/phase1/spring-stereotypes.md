# 哪些 Java 类能进入 Spring 组件判断

IU-263.8311.190。由 SpringAutowiredFieldsWarningInspection.checkClass 的 52 进入 SpringCommonUtils.isStereotypeComponentOrMeta。对照同包 SemContributor 注册、JAM 类型静态初始化、Fernflower 和 javap。下文的注册条件是代码可达条件，活动扩展还取决于安装、加载和项目状态。

## SemKey 的展开和缓存

1. 13 的 isSpringBeanCandidateClass 要求 PsiClass 非 null、有效、非类型形参、非注解类型、全名非 null 且非局部或匿名类。34 用 JamService 查询 `JamPsiMemberSpringBean.PSI_MEMBER_SPRING_BEAN_JAM_KEY`。它是 JAM_ALIASING_ELEMENT_KEY 下名为 PsiMemberSpringBean 的子键。这里只测所得元素非 null。
2. JamService.getJamElement(key, psi) 遇无效 PSI 抛 PsiInvalidElementAccessException，32 调 SemService.getSemElement，调用内再次出现的失效异常会包进含新旧元素的 RuntimeException。SemService 从 getSemElements 结果取首项，空返回 null。
3. SemServiceImpl.ensureInitialized 双检 volatile State，锁内 buildState。28 用 SemContributor.EP_NAME.processWithPluginDescriptor 让项目按插件描述符实例化提供方。实例化取消重抛，不适用者跳过，其他实例化异常记错误。可用才 registerSemProviders，按 SemKey 建多值表。77 逐键 putInheritors，沿 supers 递归，用 LinkedHashSet 为各父键记原键和自身。不能只看以父键直接注册的提供方。EP 变化、项目根变化和退出 dumb 模式都清空 State。
4. getSemElements 的 27 在 PSI 的 SEM 用户数据取按整数键 ID 存储的结果。全局 PSI 修改数不等，getUpToDate 在 45 同步 refresh，仍等于预期旧计数才 clear 并更新。36 的 findCached 按展开次序看每个子键，缺任意一个返回 null。单个非空列表原样返回，多个用 LinkedHashSet 保序合并，均空返回空表。
5. 未全命中在 56 重新收集。整次共用 ProcessingContext。SemRegistrar.registerSemElementProvider 先 place.accepts，命中才调用提供函数。createSemElements 对每键按注册顺序调用，跳过空集合和 null 元素。collectSemElements 在 93 或 179 处理单键或多键，228 仅 StackStamp.mayCacheNow 且有缓存容器才按键写入，含空表。合并结果为空、单元素各有专门返回，多项 312 按 distinct 保序去重。getSemElementsNoCache 仍读已有缓存，只在重新收集时传空容器。

## 直接注册和组合注解

SpringSemContributor.isAvailable 要求[项目含 spring-core](spring-library.md)。静态初始化中从 PsiMemberSpringBean 派生的键以及注册条件如下。直接路径 JamMemberMeta.register 同时注册 meta、JAM、子级和各 archetype 的注解元信息。JAM 通过 PsiElementRef.real 包装原元素交给 creator。PsiModifierListOwnerPattern.withAnnotation 调 modifierList.hasAnnotation，要求有修饰列表。

| 提供方和条件 | 与类查询有关的注册 |
|---|---|
| SpringSemContributor，非注解类 | 直接 `org.springframework.stereotype.Component`，`javax.inject.Named`、`jakarta.inject.Named`、`javax.annotation.ManagedBean`、`jakarta.annotation.ManagedBean` |
| 同一提供方，50、57、64、71 | 分别为 context.annotation.Configuration、stereotype.Service、Controller、Repository 的直接与组合路径。均排除注解类型，配置类这一路还排除 abstract |
| 同一提供方，90 | CustomSpringComponent 只取组合注解。根依次为 stereotype 下 Component、Controller、Repository、Service，两种 `org.springframework.config.java.annotation.Configuration` 和 `org.springframework.context.annotation.Configuration`，以及 javax、jakarta 的 inject.Named |
| 同一提供方，PsiClass 模式 | 直接 `org.apache.ibatis.annotations.Mapper`、`org.mapstruct.Mapper`，在这里没有读取 componentModel |
| SpringDataSemContributor，项目含 org.springframework.data 的 spring-data-commons | 直接 `org.springframework.data.repository.RepositoryDefinition` |
| SpringMVCSemContributor，项目含 Spring 的 spring-webmvc、spring-webflux、spring-web 任一 | 直接 `com.vaadin.flow.router.Route` |
| SpringBootMvcSemContributor，项目含 spring-webmvc 或 spring-webflux | SpringRequestBaseUrlElement → FeignClientBase 的子键。`org.springframework.cloud.netflix.feign.FeignClient` 与 `org.springframework.cloud.openfeign.FeignClient` 各有直接注册。CustomFeignClient 的组合路径还排除注解类及 private 类 |

ContextJavaBean 的 BEAN_JAM_KEY 和 MessageChannel 的 JAM_KEY 也关联该父键。登记 `@Bean` 和自定义 Bean 的地方用非构造方法模式，不能直接据此把方法所在类当成组件。它们与类级语义的第二个关联点是按 Bean 类型检索并检查返回的指针。以上从 Spring 相关包中的父键字段引用继续查子键及注册，未证明外部插件无法增加别的子键。

## 组合路径的先后

* SpringSemContributorUtil.registerMetaComponents 对同一模式登记两项，先 metaKey 的生产器，再 semKey 的生产器。后者取前者首个 meta，只有非空才 createJamElement。`lambda$createFunction$0` 在 11 排除 dumb 模式，排除注解类型，44 要求项目含 Spring，66 在能找到模块时要求模块有 Spring。95 如启用定制实现过滤，以**首个根**查 JamCustomImplementationBean 扩展，将匹配的自定义全名和含测试的子注解名加入集合。该版静态 XML 中两个 spring.jam.customMetaImplementation 都针对 Qualifier，不能拿它们过滤 Component。
* 111 调 MetaAnnotationUtil.findAnnotationsByMeta。20 先以 AnnotationUtil.findAnnotations 取直接根，映射成解析的注解类，去 null。100 在其后拼接惰性流，枚举修饰列表 getApplicableAnnotations，按每个解析的注解类再逐个查根。解析先用 resolveAnnotationType，失败若有全名则通过 JavaPsiFacade 在注解的 resolveScope 查类。间接命中返回使用处注解的类。
* metaAnnotationCached 在被查注解类上按目标全名建 ConcurrentFactoryMap，UastModificationTracker 为依赖。findMetaAnnotation 在 10 压入当前类，每次弹栈后 46 用 skipExternal=true 查直接目标，未中在 61 枚举其已解析注解，HashSet 新增成功才于 111 压栈。后压者先查，初始类没有预先放入 visited。空栈且未中返回 null。
* includeRootAnnotations 为真直接允许，否则排除定制实现、全名缺失和根本身。128 只取首个通过的类，163 以它的全名创建 JamMemberMeta，执行可选的 stereotype consumer 和自定义注解元数据登记。若未取到且成员为 ClsMemberImpl、允许根，另遍历 getAnnotations，排除缺全名及以 org.springframework.stereotype、org.springframework.context.annotation、javax、jakarta、java.lang、org.jetbrains 开头者。能解析类型且该类型直接具有任一根才使用它。

`crates/inspect/src/spring.rs` 的 is_candidate 和 component 分别按声明种类与局部性、解析到 Component 的元注解路径判断。`annotations.rs` 以已解析的类型库做匹配。当前没有对应上述多提供方键集合及按插件、模块、类模式分流的完整语义。另需核实非 Java UAST 的修饰列表、运行时新增提供方和各扩展的实际加载状态。
