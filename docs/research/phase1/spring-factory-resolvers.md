# Spring 工厂如何从上下文取类型

IU-263.8311.190，承接[工厂类型选择](spring-factory-products.md)。按 REA 清单中的 2 个通用、7 个专用解析器和 AbstractTypeResolver、AbstractProxiedTypeResolver、StringExpressionHelper、BooleanValueConverter 的 JVM 实现核实。空集合只表示本解析器未给出产物，上层仍可继续猜测。

## 名称、属性和引用

* SingleObjectTypeResolver 将类型串按分号拆入 HashSet。context 为空则空。FactoryPropertiesDependentTypeResolver 按属性顺序取第一个非 null 值立刻转换，空串也结束继续查找。本版 12 条分别使用 serviceLocatorInterface、serviceType、proxyInterface 或 serviceInterface。
* SpringBeanCoreUtils.convertToNonNullTypes 要有效 identifyingPsiElement，排除空白名，回调 25 以该元素所在文件的 resolveScope 查类，命中取 class type，未中在 44 用该元素作上下文 createTypeFromText，IncorrectOperationException 按空处理。丢弃空项后收成集合。
* AbstractTypeResolver.getPropertyValue 对 XML SpringBean 经 SpringPropertyUtils.findPropertyByName 读 valueAsString，其他只有 SpringJavaBean 走下节的 setter 路径。类数组属性先看非 null 字符串，按逗号拆再 trim 放入 HashSet。没有字符串才看 SpringProperty，按 list、set、array 顺序取首个具有实际 XML 的容器，收非 null 字符串，LinkedHashSet 去重。
* isBooleanPropertySetAndTrue 要求字符串非 null，BooleanValueConverter.getInstance(true).isTrue 在 1、5 对唯一 `true` 做区分大小写的二分查找。isBooleanPropertySetAndFalse 是值存在且上式的 isTrue 不成立。这里没有走 fromString 的 trim、空值许可或合法值检查。显式启用 CGLIB 指 proxyTargetClass 或 optimize 任一命中 true。
* getTypeFromProperty 对实际内嵌 Bean 在 58 调 getEffectiveTypes，数组非空且 PsiManager 非 null 取第一项。此处按扩展处理并在 false 停，收集结果**为空时才放原始 beanType**，与[常规有效类型](spring-effective-types.md)的合并顺序不同。其余在 89 走 findReferencedBean，先 getRefValue，再对 SpringInjection 尝试 refAttr、实际 ref 中的 bean、local、parentAttr。没有 ref XML 时还可从嵌套 bean XML 建指针。
* getTypeFromBeanName 在 22 用 DOM 文件取 SpringModel，缺失 UNKNOWN，28 以名字 findBean，按模型深度优先遍历并取首项。属性引用和名字引用的末端都要求目标指针及其 Bean 类存在，且不是 FactoryBean，才给 class type。getAllInterfaceNames 对接口只取自身。对类逐级沿超类收直接接口到 HashSet，再取接口全名。

## 专用解析器

| 接受的工厂简称 | 取值顺序及退出 |
|---|---|
| TransactionProxyFactoryBean | 要 SpringBean，target 类型存在且显式 CGLIB 时直接给目标。否则先 proxyInterfaces，非空立即转换。再看目标接口集合，空才退回目标。目标也无则空 |
| ProxyFactoryBean | 要 SpringBean，getTargetType 在 12 尝试 target，36 取 targetName 指向的非工厂 Bean，100 对 targetClass 以项目 allScope 查类。getObjectType 在 24 看目标与显式 CGLIB，46 查 proxyInterfaces，79 查 interfaces。均未中而目标存在时，只有目标接口非空且 131 的 autodetectInterfaces 未显式为假才转换接口，否则返回目标 |
| ScopedProxyFactoryBean | 从 targetBeanName 取非工厂目标，缺失为空。只有 proxyTargetClass 显式为假才尝试目标接口，非空立即转换。否则返回目标 |
| BeanReferenceFactoryBean | 只以 targetBeanName 找非工厂目标，成功给单项 |
| FieldRetrievingFactoryBean | UtilConstantTypeResolver 只收 SpringConstant。按 staticField 最后一个点拆类和字段，类名中美元符替换为点，模块 runtime 范围不含测试。查类后 findFieldByName 含继承，命中取字段类型 |
| MethodInvokingFactoryBean | 要 SpringBean、非空 targetMethod 和模块。targetObject 先看引用，有引用即取其有效类型，未引用且为 SpringProperty 才看实际内嵌 Bean。仅恰好一个有效类型才直接转类返回。未走这个出口则以 targetClass 在传入范围或项目 allScope 查找。76 查含继承的同名方法，111 直接取首个方法返回类型，不按配置参数做重载选择 |
| MapperFactoryBean | MyBatisPlaceMapperTypeResolver 对 SpringBean 取 mapperInterface 属性的非 null 字符串，按名称路径转换 |

## Java setter 和字符串求值

1. getJavaBeanPropertyValue 在 18 解析 Bean 方法返回的类类型，PropertyUtilBase.findPropertySetter 按建议 setter 名查含父类的方法，取第一个非静态、符合简单 setter 且还原属性名相同者。38 在 Bean 方法的 LocalSearchScope 内找调用。StringExpressionHelper.searchMethodCalls 在 37 严格 MethodReferencesSearch，去重引用，89 向上取 PsiCall 再放入 HashSet。取首次遍历到的单实参调用，缺失则空。
2. 实参为类字面量，取操作数的 PsiClassType 解析出的类全名。否则仅 setter 参数能解到 java.lang.String 时在 71 走 evaluateExpression，取返回对的第二项。evaluateExpression 在 18 用本次共享的 visited 集阻止重复进入，36 对字面量用 ElementManipulators.getValueText。51 引用能解变量且有初始化式时先在 80 递归求值，非空即返。
3. 方法调用在 109 解析为 PsiMethod，未解直接空。155 在主体内收有值的 return 表达式到 HashSet，访问器不进嵌套类与 lambda。194 按迭代顺序取首个能求值者，都失败或无主体则 212 对方法元素本身递归。其他输入在 219 尝试[常量求值](constant-evaluation.md)，只收字符串。265、287 对二元及多元表达式逐项递归，任一失败整体为空，全部成功顺序拼接。这个回退没有另查操作符。
4. 292 从 DfaUtil.getPossibleInitializationElements 取可能的初始化式，329 逐个递归取首个成功。引用先以 DefUseUtil.getDefs 找变量到达定义，缺失再以 DfaPsiUtil.getVariableAssignmentsInFile 在文件内搜，literalsOnly=false。单纯字面量及调用经各自先前分支处理。到达定义、赋值串展开和注入规则都有共享的控制流依赖。

`crates/inspect/src/spring.rs` 的类型及映射判断尚未接入这些取值路径。文件内引用、数据流、XML 代理引用解析以及运行时扩展需继续分层复核。未执行 Spring 或 Rivo。
