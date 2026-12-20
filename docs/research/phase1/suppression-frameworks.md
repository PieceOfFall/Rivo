# Java 可命中的 UAST 抑制器

IU-263.8311.190。发行包的 lang.inspectionSuppressor 有 30 条声明、29 个不同实现，SASS 与 SCSS 复用。Java 有 [JavaInspectionSuppressor](java-suppression.md) 及 [Lombok](lombok-suppression.md)。另外有五条 UAST 元语言注册，以下核对其 isSuppressedFor 以及下游。何时进列表见[语言分派](suppression-dispatch.md)。字节码位置各从所在方法零点起算。

## SpringCacheableInspectionSuppressor

只接受 PsiIdentifier。24 ID 恰为 `UnusedReturnValue`，39 在项目中检出 Spring，48 找到所属模块且 60 模块也检出 Spring，83 含自身找 UMethod。取模块项目的 JamService，110 取 javaPsi，118 查询 SpringJamCachePut.CACHE_PUT_JAM_KEY，非 null 才抑制。各前置失败都给 false。没有以方法名、返回类型或标识符文本单独判断的步骤。

SpringCacheableSemContributor.isAvailable 先查项目的[库状态](spring-library.md)。registerCachePut 在 20 注册类元数据，33、36 把非构造方法且带 org.springframework.cache.annotation.CachePut 的模式绑定到 SpringJamCachePutForMethod.META。PsiModifierListOwnerPattern.withAnnotation 要求修饰列表存在并通过 hasAnnotation。由 SemKey.subKey 的构造调用可追到下列分叉，查父键的规则见 [Spring 语义服务](spring-stereotypes.md)。

* 标准方法键 → CACHE_PUT_JAM_KEY → CACHEABLE_BASE_JAM_KEY → CACHEABLE_ROOT_JAM_KEY。抑制器在方法上询问这条链的第二个键，类上的注册所用 PSI 不同。
* 69、102 另行注册自定义组合注解，方法键 → CUSTOM_CACHE_PUT_JAM_KEY → CUSTOM_ROOT_JAM_KEY → CACHEABLE_ROOT_JAM_KEY。直接注解和组合注解两支在更上层会合。
* SpringCachingGroupsForMethod 的键来自 CACHING_GROUP_JAM_KEY，后者直接在 JAM_ELEMENT_KEY 下。不能因分组包含 put 或两种实现都实现 SpringCachePutMarker 就断言该查询命中。

## 四条 Optional 规则的公用结构

每个抑制器各自比较 `OptionalUsedAsFieldOrParameterType`，再查环境。Spring、CDI 与 JAX-RS 在 27 查项目，36 查模块，缺模块给 false，48 查模块库。Micronaut 在 33 仅先查项目。前三个 59、Micronaut 44 将**传入元素本身**尝试转换为 UFile。

* 转换成功时对 UFile.classes 逐项取 javaPsi，执行各自的全称判断。有一个不合格立即 false，空列表为 true。每个抑制器独立做完整的 all，不能先把多个框架接受的类集合并。
* 转换失败才调用 getUastParentOfType(UClass, strict=false)，找不到返回 false。类判断调用点 Spring、JAX-RS 是 156 和 204，CDI 是 157 和 206，Micronaut 是 139 和 187。
* Spring 用 SpringLibraryUtil.hasSpringLibrary 和 [SpringCommonUtils.isStereotypeComponentOrMeta](spring-stereotypes.md)。JAX-RS 用 RSUtils.hasRestLibrary 查 javax.ws.rs.Path 或 jakarta.ws.rs.Path。isResourceClass 把这两个全名与标志 1 传给 [AnnotationUtil.isAnnotated](annotation-lookup.md)，启用 CHECK_HIERARCHY。CDI 与 Micronaut 见下文。

## CdiCommonUtils 的实际名单

isCdiAvailable 与 isCdiInstalled 检查 javax.enterprise.inject.Instance 或 jakarta.enterprise.inject.Instance，模块为 null 或已释放给 false。isClassContainsCdiAnnotations 调用的是 **PsiClass 重载**。20 在类上 findAnnotation，29 枚举字段并在 56 查，71 枚举方法，98 查方法本身后 113 枚举它的参数，145 逐个查。任何命中即停止。

collectCdiBeansAnnotations 的 lambda 5 到 84 顺序加入下列列表，91 用 List.copyOf 冻结，缓存挂在模块上，依赖 OuterModelsModificationTrackerManager 与 JavaLibraryModificationTracker。

1. getCdiAnnotations 在 dumb 时给依赖 DumbService 的空列表，否则依赖库修改。findCdiAnnotationsFromCdiAnnoConstants 在 10 反射 public fields，35 静态取值。String 直接加入，JavaeeClass 在 77 用 all 按 javax、jakarta 双名扩展。访问失败转 AssertionError。此版[常量表](cdi-suppression.tsv)全是 JavaeeClass，34 项各自的字符串装载与字段写入偏移已经对过静态初始化。表序不承诺反射顺序。114 在模块含依赖与库的范围按 findClass 成功与否过滤。
2. 14 加 Qualifier 及其派生注解名，递归查询不含测试。25、39、53、67 分别加 NormalScope、DeploymentType、Stereotype、Scope 标注的直接子类型，取非 null 全名。这五处取每个指定注解的 fqn(module) 时，JavaeeType.discover(module, hint) 优先模块库中存在的 jakarta 名，否则用 javax。
3. 81 加 CdiCustomizationManager.getCustomBeanAnnotations。dumb 时空并依赖 DumbService，正常时依赖库修改。按 cdi.annotationsProvider 扩展顺序平铺各自的 getCustomBeanAnnotations，再在模块含依赖与库的范围要求 findClass 成功。没有取同一提供器的 listener、qualifier 等其他列表。

| 提供器 | 送入过滤的名称 |
|---|---|
| DeltaSpikeCdiAnnotationsProvider | org.apache.deltaspike.data.api.Repository |
| MPCdiAnnotationsProvider | org.eclipse.microprofile.health 下 Liveness、Readiness |
| JakartaDataCdiAnnotationsProvider | jakarta.data.repository.Repository |
| RSCdiAnnotationsProvider | javax.ws.rs.Path、jakarta.ws.rs.Path、org.eclipse.microprofile.rest.client.inject.RegisterRestClient |
| QsCdiAnnotationsProvider | io.quarkus.qute.i18n 下 Localized、MessageBundle 以及 io.smallrye.config.ConfigMapping |

## Micronaut 的 PsiClass 到 JAM

MicronautUtils 用 `io.micronaut:micronaut-core` 查库。MicronautBeanUtilsKt.isBeanMappedClass 排除 null、类型参数、private、注解、enum、没有限定名、局部或匿名类。再查项目库，isStereotypeComponentOrMeta 重判候选，要求该类的 PSI_MEMBER_BEAN_JAM_KEY 有 JAM 实例。键出自 JAM_ALIASING_ELEMENT_KEY。核对 micronaut.jar 中 JamPsiMemberMicronautBean 的继承及 SemKey 初始化，两者不能互换。例如 MnRepository 继承 MnSingleton，但它的注册键直接用 PSI_MEMBER_BEAN_JAM_KEY.subKey。

MnSemContributor.isAvailable 要有项目库。registerSemProviders 依次注册 beans、HTTP、WebSocket、management、消息队列、cache、data。按类查键时要分清方法、字段与类注册。以下为类路径。

* 一般用非注解且非 private 的类模式。直接注册 Factory、Prototype、ConfigurationProperties、Refreshable、ThreadLocal、Infrastructure。HTTP 先以非 private 类接 Controller，再以非注解的模式接自定义 Controller、Filter 与 Client。另有 ServerWebSocket、ClientWebSocket、Endpoint、KafkaClient、KafkaListener、RabbitListener。RabbitClient 在 MnRabbitClient.register 对同一限定名注册两个 META。类候选仍须通过 isBeanMappedClass。
* 动态注册在 registerMetaComponents 先注册 metaKey，再注册 semKey。createFunction 的 lambda 在 28 拒绝 dumb、49 拒绝注解类、64 查所属模块、72 取候选注解名，117 按 AnnotationUtil.isAnnotated(member, name, 0) 找第一个成功者，130 造 meta。第二个提供器在 13 取此 meta，若存在则以真实 PsiElementRef 在 32 生成 JAM。缺失给 null。
* Singleton 没有模块库时取 javax 与 jakarta 两个根名。有库时按模块是否有两个命名空间的 inject.Inject 类决定取哪套 Singleton 子注解。两者都有则 javax 后 jakarta，仅有 javax 取 javax，否则取 jakarta。从中排除已单独处理的 Factory、ConfigurationProperties、Client、Filter、KafkaClient、RabbitClient、Endpoint。
* Bean 与 Controller 没有模块库时各用单个根名，有库则取 JamAnnotationUtil.getChildAnnotations。动态 Controller 去掉根 Controller。动态 Bean 排除 Controller 集合以及 Prototype、Infrastructure、Refreshable、ThreadLocal、Controller、KafkaListener、RabbitListener、ServerWebSocket、ClientWebSocket。
* 反查 Kotlin 的三个函数引用类 registerNamedBeans$1、registerEachBeans$1、registerData$1。Named 的模式接受两种 Named，取名按 jakarta、javax。Each 的外层模式已要求 EachBean，内部列表才有 EachBean 与 EachProperty。Repository 有模块时先取直接被 Repository 标注的注解类名，再附加 Repository，缺模块只给根名。

## 子注解集合

MetaAnnotationUtil.getAnnotatedTypes 的模块缓存按全名惰性查询，依赖 UastModificationTracker，在不含测试的模块、依赖及库中定位根注解，只返回 getChildren。getChildren 检查 ANNOTATION_TYPE 或 TYPE 目标和全名，再用 AnnotatedElementsSearch.searchPsiClasses。遍历检查取消并保留注解类型。集合按限定名哈希及相等性去重。

getAnnotationTypesWithChildren 与 getAnnotationNamesWithChildren 的模块缓存按全名与 includeTests 组合，依赖外部模型与库修改。类缺失、不是注解或没有文件给空。先在模块含依赖与库的范围定位。库内根先从 moduleWithLibrariesScope 与库范围的交集递归收集，缓存依赖库修改。再把库结果或源码根作为起点，保留起点并在源码范围递归查未见过的子项。空范围直接返起点。源码范围取模块及依赖，按开关与生产范围求交，再与项目注解文件范围求交，后者合并 Java 注解继承文件和非 Java 直接继承搜索。名称版去 null 后排序。JamAnnotationUtil 的模块无效时取单个根名，有效时 includeTests=true。

Rust `76d1a4b` 的 `crates/inspect/src/suppression.rs` 及 `crates/inspect/src/spring.rs` 分别处理 ID 覆盖和部分组件判断。要另核对 UAST 视图、模块、项目与文件的量词、JAM 子键及注解查找范围。非 Java 语言的抑制器、运行时可用性、跨语言索引和 UAST 转换未由此证明。
