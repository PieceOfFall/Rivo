# SpringFactoryBeansManagerImpl 的产物类型

IU-263.8311.190。接[有效类型](spring-effective-types.md)的 factory 分支。对照 REA 清单对应的 intellij.spring.core.analysis.services.jar，`resources/factories/factories.xml` 的 SHA-256 为 `4ce0b66ef219edf6722de20997a133f934dea6ddb3ed7249f2683d61a634a55d`。本页记录静态选择及回退。具体属性取值见[工厂解析器](spring-factory-resolvers.md)。

## 初始化与实际选择

* 构造器 27 至 88 依次建 TransactionProxy、Proxy、ScopedProxy、BeanReference、UtilConstant、MethodInvoking、MyBatis 七个解析器。104 用 XmlSerializer.deserialize，断言 factories 非空。跳过空或 trim 后为空的工厂名，187 以原名为键存入 HashMap，值可为 null。FactoryBeanInfo 只绑定 factory、objectType、propertyNames。即便资源上有 resolver 属性，也没有根据其内容反射加载类。
* getObjectTypeResolver(info) 依次试非空白 objectType，17 建 SingleObjectTypeResolver。否则非空白 propertyNames 在 43 建 FactoryPropertiesDependentTypeResolver。都无值才在 85 按构造顺序测试 accept，首个接受即返回，全部拒绝给 null。
* [逐项选择](spring-factories.tsv)按资源中 factoryBean 文档次序编号。对照构造器 invokespecial 顺序与七个 accept 方法的 ldc 和 String.equals，核对 100 个不重复工厂。72 条固定类型，12 条按属性，7 条命中专用解析器，9 条值为 null。固定类型中四项有两个名称，三项有四个。表中 argumentCount 仅统计拆分后的类型名或属性名个数。第 86、87、88 项尽管写了 resolver，以上分派仍落在 null。另有 83、89 至 93。isKnownBeanFactory 在 5 用 containsKey，故值为 null 也属于已知键。
* 类上的 getObjectTypeResolver 缓存以该类为显式依赖。doGetObjectTypeResolver 在 21 用实际类全名直接取非空值。失败依 HashMap 的 keySet 枚举，99 在工厂类 resolveScope 查注册类，113 用 `factoryClass.isInheritor(注册类, false)`，127 取第一个匹配且非空的值。没有为多条继承命中另行排序。registerFactory、unregisterFactory 直接改表，没有在这两个方法里看到上述类缓存的主动失效。

## getObjectTypes(factoryType, context)

1. 只解 PsiClassType，48 用解析器处理当前 Bean 上下文。已有非空结果直接并入 HashSet。空则 71 对可解析类 guessObjectTypes。缓存 CACHED_OBJECT_TYPE 在工厂类上。结果全是类类型时依赖工厂类和每个可解的结果类，出现非类类型则改为全局 PSI 修改计数。
2. doGuessObjectType 在 1 经 getProductTypeMethod 查 `findMethodsByName("getObjectType", true)` 的首个无参成员，含继承。没有方法立即空。有编译方法和虚拟文件走下节，退出时即使没有识别到类型也不落入源码分支。
3. 其他情况 115 读 body。只对恰好一条 PsiReturnStatement 且有返回值特殊处理。178 类字面量取操作数类型。普通类类型取 PsiTypeUtil.findType(Class.class)，存在时 243 用 **返回表达式类型.isAssignableFrom(Class 类型)**，成立在 254 直接返回 getClassTypes 的结果。SpringCommonUtils.resolveGenerics 解析类后按形参顺序逐个替换。只有一个结果才继续，若其为解到类型参数的类类型，返回该参数全部 extendsListTypes 的集合，否则返回单项。其他非类表达式类型若非 null 且不等于 PsiTypes.nullType() 也直接返回单项。
4. 有方法但源码形状未中，300 按工厂**声明类**的 class type 取 FactoryBean 第零个泛型实参，erase=false。这个位置仅排除 null。外层对猜测到的非空集合只加非 null 项。猜测集合为空才在 100 改用最初传入的 **factoryType** 取同一形参，这次还排除 canonicalText 为 java.lang.Object。最终返回 HashSet 转数组，不能假定按 XML 顺序。

## 编译类的 ASM 访问器

61、66 对方法所在 class 的全部文件字节执行 ClassReader.accept(reader, 2)。捕获 ArrayIndexOutOfBoundsException 与 IOException，随后仍读当前结果。FactoryBeanObjectTypeReader.visitMethod 在 3 只认 getObjectType，在 18 要求泛型 signature 为空引用或以空参数括号开头。这里没有拿 descriptor 代替 signature。31 返回新的 MethodVisitor。它独立持有进度和类名，外层 reader 保存已识别的首个非空结果。

| 当前进度 | 使进度加一的事件 | 数据 |
|---|---|---|
| 0 | LDC 的常量为 ASM Type，或 GETSTATIC | Type 取 getClassName，GETSTATIC 不写名称 |
| 1 | IFNONNULL | 进入旧式类常量访问路径 |
| 2 | LDC 的常量为 String | 原样记录字符串 |
| 3 | INVOKESTATIC 且方法名为 `class$` | 不比较 owner 和描述符 |
| 4、5、6、7 | 依次 DUP、PUTSTATIC、GOTO、GETSTATIC | 分别由普通、字段、跳转、字段回调推进 |
| 1 或 8 | ARETURN | 外层尚无结果才写当前名称，随后进度加一 |

这些回调只对指定状态和操作码推进，其他指令不会统一重置进度。对整份 class 扫描后的名称在 83 交给 createTypeByTypeName。空白名称失败。先用工厂类作用域查全名，未解再以类为上下文 createTypeFromText，IncorrectOperationException 给 null。返回单项或空集合，空集合仍有外层泛型回退。

`crates/classpath`、`crates/inspect/src/spring.rs` 分别有编译声明和 Spring 使用者，目前未见按此表、专用解析器、方法指令模式及原类型回退串起来的产物判断。运行期动态注册、资源覆盖及具体 XML Bean 上下文尚未对照。
