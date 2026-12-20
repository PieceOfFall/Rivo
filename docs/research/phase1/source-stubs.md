# 源码怎样生成可查询的声明

IU-263.8311.190。上游见[索引生命周期](stub-lifecycle.md)和[工厂绑定表](stub-index-keys.md)。本页追踪 Java 轻量树的实际字段以及 PSI 读回。方法内序号为 JVM 字节码偏移。`LightTreeUtil.requiredChildOfType` 取首个子项，并断言存在，和允许缺失的 `firstChildOfType` 分开。

## 字段与方法进入索引的条件

* `JavaFieldStubFactory.createStub` 在 27 取类型。按直属子项读取文档、修饰符、名称。遇等号后选首个可用初始化节点，略过注释、空白和分号，200 调 `encodeInitializer`。new 或方法调用在 21 记 `INITIALIZER_NOT_STORED`，其他跨度严格大于 1000 的在 43 记 `INITIALIZER_TOO_LONG`，余下取节点文本。两种标记实际字符串首尾都有分号。最后保存名称、类型、初始化文本、枚举常量位、两类弃用位和文档存在位。
* `JavaMethodStubFactory.createStub` 初值为构造器，直属 TYPE 出现才置假。见参数列表时 191 调 `endsWithEllipsis`，要求列表非空且最后一个指定项的第一个 TYPE 有直属省略号。无参数列表时 267 才回父 CLASS 的 record 头按同样规则检查末组件。default 后略过注释空白、分号和代码块，249 取候选值节点文本。277 构造器返回类型用 NULL 哨兵，其他在 286 建类型，322 打包构造器、注解方法、可变参数、文档弃用、注解弃用和文档存在位。方法序列化器只有在注解方法位成立时额外存默认值。
* `JavaParameterStubFactory` 与 `JavaRecordComponentStubFactory` 要求标识符并从类型读 ellipsis。源码参数初始不带自动命名位，组件另看修饰符上的 Deprecated。`JavaTypeParameterStubFactory` 取标识符作为名称。参数列表、类型参数列表、导入列表、类初始化块、record 头、注解参数列表各有独立的结构节点。类名、匿名和隐式类另见[建键条件](stub-index-keys.md)。

## 类型、数组维度与注解路径

1. `TypeInfo.create` 若为枚举常量，在 39 取父类的完整限定类型，51 即返回。普通声明记录直属 TYPE，另计直属左方括号。多字段共享一个类型时，缺 TYPE 的字段在同父的 FIELD 列表按位置向前找，221 取首个有直接 TYPE 的字段。这里不复制前一个变量名字后的数组维度。
2. 277 调 `fromTypeElement`。基本类型按 token 文本找种类，嵌套 TYPE 递归，DUMMY_ELEMENT 对文本调 `fromString`，164 对引用调 `fromCodeReference`。引用按限定符递归，把每层标识符接到已有外层，该层参数列表只取直属 TYPE，出现参数列表却无前置类型时抛错。问号先建通配符，extends 或 super 最后包装。左方括号和省略号在 235 或 257、260 追加数组或变长维度，缺少类型抛非法参数异常。
3. `create` 在 293 再套声明外维度，构造同等长度的全零路径前缀，335 收集注解，340 安装。`collectAnnotations` 先数本层全部左方括号，再走子项。遇派生子类型，若已见上界/下界关键词则追加 2，否则追加本层全部数组深度个 0。直接注解只追加已走过的左括号数个 0。`collectAnnotationsFromReference` 对外层递归追加 1，对实参按序追加 3 和下标，对直接注解使用当前前缀。路径容器与[二进制签名](binary-signatures.md)共用，但两边的构造过程不同。
4. `JavaClassReferenceListStubFactory` 先对每个直接代码引用的完整文本调用 `TypeInfo.fromString`，非法参数异常才递归取限定符和标识符，完全缺失时给空名字。文本路径识别常见类型、通配符界、数组和省略号。以右尖括号结束时反向计深度，在第一层逗号分割后翻转，若此前还有参数化的外层，则要求跟随点号并递归取外层。没有结尾右尖括号时可直接按引用文本处理。

## PSI 读取与重新解析

`PsiMethodImpl.isConstructor/isVarArgs` 优先读 green stub，缺失时分别看返回类型角色和 `PsiImplUtil`。构造器 `getReturnType` 为 null。其他返回类型、参数、record 组件和字段在普通 stub 存在时用 `JavaSharedImplUtil.createTypeFromStub`，把 `annotatedText` 交给解析工厂，以原声明为上下文重建类型元素并取类型。字段缓存用软引用。没有 stub 时清缓存，字段共享首声明的类型元素，缺类型时记错并返回 nullType。参数无类型或 lambda 推断类型走 lambda 专用推断。

`JavaSharedImplUtil.getType` 从字段或参数的名字、方法的参数列表之后扫相邻节点，略过空白和注释，按遇到的注解分组，左方括号将该组插到列表头，右方括号继续，其他节点停止。要求 stopAt 而未找到对应维度则为空。按分组顺序给基础类型包数组，原类型为 ellipsis 时末级另建 ellipsis。每一层独立带容器可空性上下文和注解。

* `PsiMethodImpl.getParameterList` 没有列表时按方法和 PSI 修改计数缓存轻量列表，列表自身 getText 为空引用。按所属类 record 组件顺序创建 `LightCompactConstructorParameter`。声明范围、上下文和所属文件跟构造器，偏移和导航目标跟组件。在副本中先查构造器再按参数下标查。`LightRecordComponentModifierList` 只转交目标适用的组件注解。缺失 throws 列表则抛断言错误，附文件与子节点信息。
* `PsiAnnotationMethodImpl.getDefaultValue` 有 stub 时空文本返回空，否则用软引用，未命中把文本放入临时注解的唯一无名实参并在方法上下文解析。无 stub 时清引用，沿语法节点找 default 后首个注解成员值。
* `PsiFieldImpl.hasInitializer` 有 green stub 时仅检查初始化文本是否为 null。`getDetachedInitializer` 缺 stub 或命中任一省略标记时在 13 或 57 读取真实 AST。空文本返回空。普通文本 80 按字段上下文创建表达式，106 把它的轻量文件设为只读。
* `computeConstantValue` 限 final 并进入[常量缓存](resolve-cache.md)。`_computeConstantValue` 限基本类型或 java.lang.String，再取初始化表达式，检查 `PsiAugmentProvider.canTrustFieldInitializer`。被允许才由 `PsiConstantEvaluationHelperImpl.computeCastTo` 带已访问变量集、关闭溢出异常进入 Java 求值器，再转为声明类型。
* 扩展按当前索引上下文的可用性筛选，首个报告可能改写就不信任，取消重抛。已注册的三个实现中 Lombok 覆盖该方法。dumb 时不报告改写。`lombok.Builder.Default` 直接报告，`Getter.lazy` 默认 false，开启后通常报告改写。其中特例为初始化表达式是方法调用且限定引用解析到有所属类的字段，改由 `InitializationUtils.isInitializedInConstructors` 判断该字段，要求至少一个构造器且每个都满足 `methodAssignsVariableOrFails`。详见[扩展来源](generated-members.md)。分支可达性还取决于具体插件和工程状态。

## 文本与引用

`LightTreeUtil.toFilteredString` 对 token 和延迟节点可直接取文本。没有过滤集时，语法构建器支持的节点也可直接取文本。其他情况按子顺序写缓存，排除过滤集指定的子树。`JavaSourceUtil.getReferenceText` 过滤 Java 注释、空白和注解。

| 工厂 | 保存的信息 |
|---|---|
| 包及导入 | 包声明取代码引用。普通、静态、模块导入分别识别 JAVA_CODE_REFERENCE、IMPORT_STATIC_REFERENCE 和 MODULE_REFERENCE。直属点或 module 关键词置按需导入，另外按节点类别保存静态位和模块位 |
| 模块及其语句 | 模块要求 MODULE_REFERENCE，源码 resolution 初值 0。requires 取可空模块引用，uses、provides 取可空代码引用，exports、opens 另按顺序存目标模块，WITH 列表由引用列表工厂处理 |
| 注解与名值 | 注解整段保留，序列化用 UTF。名值对取标识符和注解成员值文本。名值下的字面量取首子文本 |
| lambda | 要求参数列表。遇左圆括号时输出一对括号，参数按逗号加空格分隔。格式化类型与名字，代码引用只保留直属标识符和实参，正文固定显示为 ` -> {...}` |
| 方法引用 | 保留表达式文本，排除 Java 注释、空白和 REFERENCE_PARAMETER_LIST。显示信息不用于重载决议 |

## Rivo 对应和边界

`76d1a4b` 的 `crates/syntax/src/java.rs` 按声明类别再枚举 variable_declarator，复用共享类型，另加当前变量的 dimensions，逐个经 `uses::expr` 读初始化。`parse.rs` 处理共享范围，`java/type_annotations.rs` 保留类型拼写，`java/visits/cost.rs` 另建访问计数。还需核实 Java 语法恢复、带上下文的类型重解析、lambda 推断、常量求值与注解目标，不把文本表示当作解析对象。
