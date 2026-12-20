# Spring 有效类型如何产生

IU-263.8311.190。由 [Bean 的两次检索](spring-bean-search.md)中的有效类型选项进入。以 IDEA 扩展声明、同版 REA 类清单和 javap 对照。BeanServiceImpl.computeEffectiveBeanTypes 在 24 先加入声明类型，74 按有效扩展列表调用 processEffectiveTypes，返回 false 停止，91 合并收集到的非 null 类型，LinkedHashSet 去重后复制列表。以下五项均已定位，表中只给 XML 明确的相对约束。每个提供方的 processor 若要求停止，提供方也返回 false。

## 五个提供方

* **factory，order=first**。SpringFactoryBeansEffectiveTypesProviders 取 beanType，经 PsiTypesUtil.getPsiClass 得类，管理器认定是 FactoryBean 才查 SpringBeanCoreUtils.getFactoryBeanTypes。后者还要求类型是可解析的 PsiClassType 且再次通过 FactoryBean 判断。严格等于 `org.springframework.beans.factory.FactoryBean` 时 68 只取泛型实参 0，不要求擦除。其余在 83 调[工厂对象类型](spring-factory-products.md)，按 LinkedHashSet 传递。库 class 通过 ProjectFileIndex.isInLibraryClasses 判定，结果以虚拟文件 path 放项目的 ConcurrentHashMap，依赖 JavaLibraryModificationTracker。其他类直接在 PSI 类缓存，依赖 UastModificationTracker。两支都用 InheritanceUtil.isInheritor 判断。
* **objectFactory**。SpringObjectFactoryEffectiveTypeProvider 只对 PsiClassType 尝试。13、25、37 依次查 `org.springframework.beans.factory.ObjectFactory`、`javax.inject.Provider`、`jakarta.inject.Provider`。每次先 resolve，项目有对应类且满足继承才中。首个为真立刻调用下述 substituteTypeParameter 取索引 0、eraseTypeParameter=false，返回空也不试下个接口。JavaLibraryUtil.hasLibraryClass 对空、已释放或默认项目为 false，dumb 时取空表。正常用项目上按全名查询的 ConcurrentFactoryMap，JavaPsiFacade.hasClass 在 allScope 查找，依赖 JavaLibraryModificationTracker。
* **SpringAopEffectiveTypesProvider** 从 Bean 所在文件取模块，无模块或非类类型直接通过。49 先 JAM，64 再 XML。模块级 JAM 缓存用含测试的 runtime scope 查 `org.aspectj.lang.annotation.Aspect`，依赖各 aspect 所在文件和外部模型跟踪器。AopAspectImpl.getIntroductions 查带 DeclareParents 的字段。XML 要求模块有 Spring facet 或 Spring 库，在模块及依赖范围找 Beans 候选，常规排除测试源，单元测试模式放行。映为 XML 文件的 Spring DOM 根后要求 Spring AOP namespace key。SpringAopProvider.addAopAspects 用 DomUtil.getDefinedChildren(root, true, false)，直接 AopAspect 纳入集合，AopConfig 加入 advisors 和 aspects。依赖匹配文件、外部模型和存在时的 facet 配置。每个 introduction 在 112 用 typesMatching 的 holder 判定，只有 PointcutMatchDegree.TRUE 才在 123 读引入接口，对非空有效类 159 提交其 class type。未知匹配不能当 true。
* **SpringDataRedisEffectiveTypeProvider** 解析类类型，限 `org.springframework.data.redis.core` 内 RedisTemplate、StringRedisTemplate、ReactiveRedisTemplate、ReactiveStringRedisTemplate 精确全名。顺序取 opsForValue、opsForList、opsForHash、opsForSet、opsForCluster、opsForGeo、opsForZSet、opsForHyperLogLog。102 findMethodsByName 的 checkBases=false，125 只交首个方法的声明返回类型，不在此处按接收者做替换。
* **beanFactoryAware，order=last**。SpringBeanFactoryAwareTypeProvider 对已解析类用 UastModificationTracker 缓存是否继承 BeanFactoryAware。用该类的 resolveScope 查 `org.springframework.beans.factory.config.ConfigurableListableBeanFactory`，45 取其 registerResolvableDependency，65 取当前类 setBeanFactory，均只查本类并要求非空。92 对前者首个方法做严格 MethodReferencesSearch，88 限定后者首个方法的 LocalSearchScope。向上取 PsiMethodCallExpression，有参数才取首个参数的类型。是 PsiClassType 时回调 64 对 java.lang.Class 取索引 0，eraseTypeParameter=true。替换后仍是类类型且可解析才用 PsiTypesUtil.getClassType 加入 HashSet。这里没有按实参重新选择注册方法的重载。

## 取泛型实参的共同条件

PsiUtil.substituteTypeParameter 只对 PsiClassType.resolveGenerics 有实际结果。未解类返回 null。字符串重载在已解类的 resolveScope 查基类，缺失也返回 null。当前类须与基类等价或深度继承它。基类形参数不足时直接返回 java.lang.Object。形参存在才经 [TypeConversionUtil.getSuperClassSubstitutor](supertype-projection.md) 把当前替换投到基类。替换器为空则 null，有替换器但该项为空且 eraseTypeParameter 为真才走 typeParameterErasure。此布尔值不对所有非空结果统一擦除。

`crates/inspect/src/spring.rs` 对声明和返回类型的检查没有以上五种附加来源的统一列表。尚需查 AOP 表达式的匹配算法、Java 方法引用搜索在局部范围的全部扩展和实际插件启用次序。未验证工程运行时输出。
