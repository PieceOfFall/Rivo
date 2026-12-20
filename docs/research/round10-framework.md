# 第十轮框架入口和检查

沿用[六项目回放的固定构建](round10.md) IU-263.8311.190 和 Temurin 21.0.13.1。每组用单独的 IDE 配置，在索引就绪后对同一文件交替调用两次 `get_file_problems` 和两次 `lint_files`，后者的最低严重性为 warning，保留检查 ID 和重复次数。每组都对照原始响应和单项检查。

## JUnit 嵌套测试

PetClinic 的 PetControllerTests 和 PetValidatorTests 中，17 条多报落在三个带有 Nested 的内部类和其中的方法。用 [NestedHooks](../../tests/fixtures/inspections/entry_points/NestedHooks.java) 分别测试项目内声明的注解和实际的 JUnit Jupiter 6.1.3、Platform Commons 6.1.3、API Guardian 1.1.2、OpenTest4J 1.3.0。两组 IDEA 每次都报 8 条 unused，de25037 都报 17 条。另有 11 条其他检查，包含命名、注解保留期、内部类静态化和测试声明合法性，单独核算。

REA 复核 junit.jar（SHA-256 前缀 f8a26ef748d8）的 JUnitEntryPoint、JUnit5ImplicitUsageProvider 和 JUnit5ImplicitUsageProviderKt，以及 intellij.java.execution.impl.jar 的 JUnitUtil。分开处理以下判断。

* nestedClassIsImplicitlyUsed 对类执行包含元注解的 Nested 检查。即使内部类私有、没有合法测试方法，类也可能隐式使用。
* isJUnit5TestClass 在普通可运行类判断之前，单独接纳具有外部类、非私有、非静态且带 Nested 元注解的类。静态嵌套类走普通路径。
* isTestMethodOrConfig 仍校验方法。私有、静态的普通 Test 方法以及普通辅助方法没有获得豁免。组合注解可以标记测试类，同时仍触发独立的测试声明检查。

原实现先对所有内部类执行静态限制，从而跳过了上述第二条路径。对照保留普通内部类、私有内部类里的测试方法和未标记的辅助方法。

`junit_and_testng_apply_distinct_class_visibility_and_method_rules` 先在同样的 17 处位置失败。分离类的隐式使用和方法的测试入口后，8 处位置逐一匹配，原集中的 JUnit 4、JUnit 5、TestNG、模块和其他入口测试共 10 项通过。

## Spring 的隐式使用

[MappedHooks](../../tests/fixtures/inspections/entry_points/MappedHooks.java) 同时包含直接注解、自定义组合注解、普通类中的映射方法、没有继承或入口的 Component 和 Service、辅助方法。下表来自同一 JPS 项目结构下每种环境的两次独立请求，各行内两次得到同一组位置。依赖用模块库，不执行项目构建。真实依赖为 Spring 7.0.10。缺依赖行另有 22 条无法解析等诊断。

| IDEA 所见的依赖 | unused 条数 |
| --- | ---: |
| 无注解声明 | 23 |
| 九个源码注解 | 20 |
| 同样声明编译到 spring-core-7.0.10.jar，无版本清单 | 20 |
| 同样声明编译到 spring-core-7.0.11.jar，有 Implementation-Version | 17 |
| 源码注解和真实 spring-core | 17 |
| 保留其他依赖和 spring-web、spring-webmvc，单独去除 spring-core | 20 |
| 实际依赖齐全 | 11 |
| 实际依赖再加 Boot 4.1.2 启动类 | 11 |

首次跑公开的 lint_files 输入，未修复版本所有环境都给出 22 条。源码中能从 import 猜出名字的直接 RequestMapping 也被当作已解析，直接 Bean 没有接入 Spring 的方法入口。先区分三个阶段。

1. REA 复核 SpringImplicitUsageProviderBase、SpringImplicitUsageProvider 和 SpringMVCImplicitUsageProvider。直接 MVC 注解须绑定到声明。非抽象方法的 Bean 等生命周期检查独立于模块是否启用 Spring。这些隐式使用不让所在类和所有参数自动成为入口。
2. SpringCommonUtils.isSpringBeanCandidateClassInSpringProject 和 SpringImplicitUsageProvider.isMappedBeanClass 检查可用的类与组件元注解。直接标有 Component 或 Service 时，还要区分非 Object、Record 的已解析父类型、带入口方法以及构造器路径。SpringLibraryUtil.hasSpringLibrary 和 JavaLibraryUtil.getJpsLibraryVersion（intellij.java.jar，SHA-256 前缀 ed520b01a271）将项目的库名判断和模块的版本判断分开。JPS 在主清单查 Implementation-Version，缺失时查 Spring-Version。ANY 从 1.0 起。
3. SpringMVCSemContributor.isAvailable（intellij.spring.mvc.impl.jar，496813048753）检查项目里是否有 spring-web、spring-webmvc 或 spring-webflux。SpringControllerUtils.isJamRequestHandler 要求非静态且非构造器。SpringSemContributorUtil.createFunction（intellij.spring.jar，8295c2e647d2）在为组合注解建立模型前又分别检查项目与所属模块的 Spring 核心库，随后才按元注解声明查找 RequestMapping。这个条件解释了单独去掉核心库时的 20 条。

[BeanHooks](../../tests/fixtures/inspections/entry_points/BeanHooks.java) 补充了直接 Service、带接口的 Service、有 Bean 工厂方法的类、组合 EventListener、普通类里的静态映射、切面和写入字段。仅注解声明时 IDEA 报 19 条 unused，e1f3a52 报 27 条。真实 Spring 和 AspectJ Weaver 1.9.25.1 下 IDEA 报 16 条，其中五条字段提示是已赋值但没有读取。保留原来的字段告警和未使用的普通事件参数。反编译 SpringAopImplicitUsageProvider（fd85e8e676d9）只能解释 Aspect 和五种通知。Pointcut 来自独立的 AopImplicitUsageProvider（aopCommon.jar，54d775928529），包括切点方法参数。不能把所有通知、所有参数都视为被调用。

再将九个注解编进单个 JAR，单独添加一个没有类的 spring-webmvc-7.0.11.jar。依次将注解包作为 api.jar、没有版本清单的 spring-core 和带版本清单的 spring-core。IDEA 对 MappedHooks 两次分别为 20、20、11 条。公开入口回归覆盖缺失、源码、无版本、仅核心、仅 Web 和两者齐全的六个组合。先前六组固定报 22 条，分离这几种提供者后全部逐一匹配位置，BeanHooks 的源码对照也从 27 处回到相同的 19 处。模块版本按已验证的编译类路径读取并随归档版本缓存。没有对 JPS facet、外部构建系统的自定义坐标或任意动态 Bean 注册作等价声明。

## 注入字段

保持 BeanHooks 和项目模型相同，只变更 spring-core 清单和 JPS 源码类型。源码声明的注解与 4.3.0 标记库在生产目录有 4 条 WEAK WARNING、1 条 WARNING 和 1 条 ERROR。4.2.9 生产目录和 4.3.0 测试目录只保留后两条。三组都另有 16 条 unused，真实 7.0.10 的结果与 4.3.0 相同。只有库名、没有有效版本的对照没有三种 Spring 检查，但保留了已写未读的提示。

* UnusedSymbolLocalInspection.visitField（intellij.java.analysis.impl.jar，fd11dec28f82）先判断私有字段是否有使用，再区分读写。其他可见性对未使用字段单独检查隐式写。SpringImplicitUsageProviderBase.hasWriteAnnotation 检查项目里的 Spring 标记，支持组合注解。Resource 对私有字段没有隐式使用。
* SpringAutowiredFieldsWarningInspection 需要至少 4.3，排除测试源码。它在组件类内逐字段检查 SpringAutowireUtil.getAutowiredAnnotations，包含 Autowired 元注解，排除 Resource。它报告整个注解的起点。ContextJavaBean 另有排除条件。
* SpringStaticMembersAutowiringInspection 报在字段或方法名。SpringUastAutowiredMembersChecker 处理不在有效 Bean 中的直接 Autowired，报在注解名称上。要区分可用组件、检测到的 Bean、可作为基类的组件、测试上下文和额外支持的父类型。两者都没有上一个检查的测试目录和 4.3 条件。上述三个 JVM 检查来自 intellij.spring.core.analysis.jvm.jar（de7a497b6e4f），第一项字段注入建议另见对应类的取证记录。

对应[公开回归](../../crates/engine/tests/analysis/dependency_checks/annotations/spring.rs)在 4.2.9 生产源码上先得到空的 Spring 结果，分离模块、源码类型和字段读写后，4.2.9、4.3.0 测试和 4.3.0 生产三组的提示位置、ID、严重性、消息和六个字段文案均通过。Bean 映射只对可解析的注解、继承关系和 Java 工厂声明收集证据，未实现完整 XML 应用上下文和自定义后处理器。

## 组合注解与类路径上限

[BootHooks](../../tests/fixtures/inspections/entry_points/BootHooks.java) 只声明源码注解时，IDEA 报 9 条 unused。给同一项目添加无版本的 spring-core 标记库时剩 6 条。真实依赖 Spring Boot 4.2.0、Spring 7.1.0、Testcontainers 2.0.5 时剩 4 条。SpringBootTestingImplicitUsageProvider（intellij.spring.boot.core.jar，93b197374acf）单独判断项目是否已配置 Spring、注解类是否可解析且直接或间接具有 ServiceConnection。它没有隐式读取字段。只有 Container 的声明仍未使用。启动类则走上面的模块组件路径。

在 PetClinic 的 CrashControllerIntegrationTests 中记录临时类路径的请求顺序，发现导入的 Assertions 中，assertThat 重载的参数和返回类型抢先占满了 96 个类的额度。直接导入的 SpringBootApplication 和 SpringBootTest 都在，但间接依赖的 Configuration、Component 和 BootstrapWith 没能加载。引入字段检查后出现 8 条新错误，因此该版本不作为已通过的结果发布。

在 [LoadedHooks](../../tests/fixtures/inspections/entry_points/LoadedHooks.java) 中，含有组合注解的 JAR 只把静态导入的一个方法从 1 个额外重载改为 128 个。两组均有匹配 String 的声明。IDEA 对两组各两次都只报 3 条 unused。e9b0638 分别报 3 和 5 条，后者多报第 8、9 行。反编译 MetaAnnotationUtil.findAnnotationsByMeta、metaAnnotationCached（intellij.java.jar，ed520b01a271），IDEA 按被使用的注解声明追踪元注解，以已访问的声明去环，不需要先展开同文件其他成员的重载。对照目标为保留原有类、字节、符号和查找上限，在加载成员签名之前解析诊断所需的注解关系。

75f2552 先遍历直接声明的注解关系，再在剩余预算内展开成员签名。五项公开测试通过。LoadedHooks 两种输入各四条完整响应均与录制一致，PetClinic 的 8 条新增误报消失。BootHooks 三种环境的 unused 位置与文案相符，每次仍缺一条 FieldMayBeFinal。BeanHooks 的 4.2.9、4.3.0、4.3.0 测试目录和真实依赖四组检查的诊断集合及重复次数吻合，完整响应仍有顺序差异。以 4.3.0 同一文件为例，两次 IDEA 的 lint_files 前三项分别来自第 32、39、21 行与第 39、32、21 行。未据此重排或放宽主表。
