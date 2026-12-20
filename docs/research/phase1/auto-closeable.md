# AutoCloseableResource 单独的访问顺序

IU-263.8311.190。对应 AutoCloseableResourceInspection，声明默认开启、WARNING，主 ID 为 `resource`。继承 AbstractBaseJavaLocalInspectionTool.isAvailableForFile，对 requiredFeatures 每一项走 PsiUtil.isAvailable。这里要求 TRY_WITH_RESOURCES，自 JDK 7 起，另有[临时假定特性](gadgets-visitors.md)的优先分支。

## 三种入口

* visitNewExpression 先调父访问。只有下述安全判断为假才走 registerNewExpressionError，传类型及 false。
* visitMethodCallExpression 在 20 先看 ignoreFromMethodCall，31 再看 MethodMatcher，39 做安全判断，任一要求忽略就停。47 再排除[契约返回同一限定符或实参](contract-return-place.md)。91 对方法名登记，传类型及 `!isStreamHoldingResource(expression)`。
* visitMethodReferenceExpression 要求 ignoreConstructorMethodReferences 为假、25 确认是构造器，35 取 PsiMethodReferenceUtil.getQualifierType。42 确认 AutoCloseable 继承，85 逐个排除 ignoredTypes。命中则直接登记整个引用，传类型和 false，没有调用变量逃逸或 close 判断。

消息键 `auto.closeable.resource.problem.descriptor` 取类型的 presentableText。第二参数控制是否构造 AutoCloseableResourceFix，故 new、构造器引用及持有资源的 Files 流在此不生成该修复。以上范围和消息再进[基类登记](gadgets-reporting.md)。

PsiMethodReferenceUtil.getQualifierType 优先取类型元素的类型。没有类型元素时，取限定符表达式的类型，仍为空且限定符为引用表达式才用元素工厂按引用构造类型。

## 安全判断和忽略项

1. AutoCloseableResourceVisitor.isSafelyClosedResource 在 5 先问 isResourceCreation。只有表达式类型匹配 AutoCloseable、未被类型排除且未作为 getter 忽略才算创建。11 的 isStreamHoldingResource 匹配 java.nio.file.Files 的静态 lines、walk、list、find，成功时 14 跳过 ignoredTypes 测试。不会跳过最前面的类型要求。getter 判断只取方法引用名，以 get 开头且不等于 getClass 或 getResourceAsStream 即满足，没有另查参数数目或属性。
2. 不是创建直接视为安全。17 找把该表达式当限定符的调用，20 用 AutoCloseable 实例的 close 匹配。ExpressionUtils.getCallForQualifier 跳过上层括号，要求父引用的限定符包住它，且该引用的父为方法调用。这里和 Files 都使用 [CallMatcher.Simple](call-type-nullability.md) 的名称、解析、实参数与声明类判断。
3. 31 找绑定变量。资源变量或 48 的 [isResourceEscaping](resource-escape.md) 为真都算安全。这里 canTakeOwnership 只要求实参属于 AutoCloseable，无须通过 ignoredTypes 和 getter 排除。未逃逸且没有绑定变量直接不安全。62–74 才询问 implicit.resource.closer 扩展，任一回答安全即可。没有调用 ResourceInspection.isSafelyClosed 的相邻语句或 isResourceFactoryClosed 判断。
4. 同版该 EP 有 LombokCleanUpImplicitResourceCloser，经 PsiAnnotationSearchUtil 判断 lombok.Cleanup。通常用变量 hasAnnotation。处于 dumb 且启用 lombok.dumb.mode.enabled，或启用 lombok.incomplete.mode.enabled 且依赖状态不完整时，遍历 owner 注解。无引用或引用名失败。引用名等于全名、加 java.lang. 后等于全名、或短名相符且引用全文等于全名可直接命中。其他短名相符的 Java 文件需有导入列表，接受对应包的按需导入、注解全名的单类导入或可能外层类的单类导入。两个 registry 缺省均 false。

默认 ignoreFromMethodCall=false、ignoreConstructorMethodReferences=true、ignoreGettersReturningResource=true。忽略类型为 java.util.stream 下 Stream、IntStream、LongStream、DoubleStream，[IOResource 的七个 java.io 类型](resource-creation.md)，java.util.Formatter、java.util.Scanner、org.springframework.context.ConfigurableApplicationContext、io.micronaut.context.ApplicationContext、org.apache.pekko.actor.ActorSystem。读设置先调父方法，每个名字为 ignoredTypes 且有 value 的 option 依次替换列表，最后读方法过滤器。写设置只按默认值差异写上述三个开关及 anyMethodMayClose、不同于默认顺序的 ignoredTypes 和方法过滤器。

## MethodMatcher 的八行默认值

按顺序加 java.util.Formatter.format、java.io.Writer.append、com.google.common.base.Preconditions.checkNotNull、org.hibernate.Session.close、java.io.PrintWriter.printf、java.io.PrintStream.printf、java.lang.foreign.Arena.ofAuto、java.lang.foreign.Arena.global。finishDefault 保存两个列表交错拼接的字符串，再调一次抛 IllegalStateException。

* matches(PsiCall) 先 resolveMethod。无方法或无声明类不匹配。find 从首行按 Pattern.matcher(methodName).matches() 比较。空表达式跳过，编译成功按字符串缓存，NullPointerException 或 PatternSyntaxException 返回 null。名字命中后用声明类 resolveScope 查该行目标类，要求声明类为它自身或后代，且目标类 findMethodsBySignature(method, false) 至少有一个。名字相同和类型同名不足以成立。
* MethodMatcher.readSettings 找第一个名为 METHOD_MATCHER_CONFIG 的 option 后就停。有 value 才清正则缓存、类名和模式两列，用 BaseInspection.parseString 按逗号拆，交替入列，末尾缺列补空串。writeDefaults 初始 false，写回按相同格式与默认串比较。

`crates/inspect` 当前代码中未查到以该短名注册的同一判断。此处只核对诊断构造和选项读取，未触发修复执行。
