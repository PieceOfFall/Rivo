# Java 快速文档的声明契约与委托

沿用[六项目](round10-six.md)的 IU-263.8311.190 和 Temurin 21。新增 Java 17 项目共 75 个 get_symbol_info 请求，包含同一源码更改包名、同名重载、静态与实例方法、返回不同种类对象和不同的前置语句。IDEA 用完成索引后的 direct MCP，Rivo 用严格 stdio。116a094 在这组请求上为 38/75。先取同一版本安装包中 intellij.java.analysis.impl.jar（fd11dec28f82），用 REA 与 Fernflower 检查下列分歧。测试样本见[方法声明](../../tests/fixtures/navigation/returns/guards/)。

## 声明的优先级和范围

DefaultInferredAnnotationProvider.findInferredAnnotation 先问 getHardcodedContractAnnotation，再处理一般的推断与抑制。HardcodedContracts.getHardcodedContracts 通过 CallMapper 检查静态方法的声明，getHardcodedMutation 提供配套的纯度。重点是解析到的声明和形参，方法体相同不意味着契约相同。

* Guava Preconditions 的静态 checkState 和 checkArgument 至少一个参数时，首参 false 即失败。静态 checkNotNull 首参为 null 时失败，后续默认分支返回第一个参数。该匹配条件没有限制参数类型。无参和实例方法没有命中。对照中的方法体即使写静态字段，命中规则后仍有 pure 属性。其他包同名声明遵循一般推断。
* Commons Lang 两代 Validate 和 Spring Assert 的 isTrue、state 与 notNull 走另一条路径，没有静态要求。notNull 返回 void 时不产生返回参数的分支。
* StandardMethodContract.toNonIntersectingStandardContracts 在委托调用前把有序规则改写为不相交的条件。直接看方法时的默认分支仍为通配符。映射 returnParameter 和 returnThis 时，DelegationContract 读取调用处对应的实参和限定表达式。没有写出接收者时，不能把被调方法的 this 直接带到调用方。单独一条调用语句也能进入委托推断。

MethodReturnInferenceVisitor.isDereferencedInside 只把局部引用用于限定另一个引用或访问数组视作直接解引用。先将一个参数传给 Objects.requireNonNull，再返回原参数，和直接返回调用结果属于两条不同路径。两个独立样例中，前者的快速文档没有方法级 NotNull。原有 Rust 返回值推断额外按调用文本识别 requireNonNull，会错误覆盖这一步。

三项新增的 stdio 回归测试在 c3162f1 上全部失败。在 a93ddac 上，含原测试的 return_inference 16 项通过，独立 IDEA 完整响应从 38/75 提高到 67/75。其余七项为返回值可修改性与集合工厂契约，一项为匿名类构造。

## 返回值可修改性与 SDK 外部契约

使用同组 Shapes 的第 51–61 项作为对照。MethodReturnInferenceVisitor.getResult 根据返回表达式的形态、方法名和分支结果合并证据，MethodReturnInferenceResult.FromDelegate.getMutability 只在没有另一条直接非空结果时合并委托。直接返回 null 的分支不妨碍另一分支提供视图信息，直接 new 一个集合或不同名的两个委托会使推断失效。JavaSourceInference.findMutability 还会检查声明的返回类型本身是否不可变。

Mutability.getMutability 按 Unmodifiable、UnmodifiableView 的次序查询。AnnotationUtil.isAnnotated 的标志 15 包含推断注解，它以返回值非空为准。DefaultInferredAnnotationProvider.findInferredAnnotation 第 92–95 行对这两种查询都返回实际推断的注解，不再逐个核对名字。于是 JDK 的外部 UnmodifiableView 返回给直接调用方时仍是视图，而再委托给这个源码方法时，第一个查询就成功。直接调用、源码再委托和普通可变集合分别设有断言。另一个分歧在 SDK 索引，Contract 的 value 和 mutates 属性以 Java 字符串字面量存放，消费契约前要先取得字符串值。List.of 的零参和有参重载有不同的契约，不能由工厂名决定。

另录 Flow 的 47 个请求，a93ddac 命中 20/47。返回字符串的同一委托在声明类型 Object 上有 Unmodifiable，在 String 上没有。两个同名调用可以合并，两个不同名的调用不能。局部变量间接返回的委托也参与这个判断。核查 ClassUtils.isImmutable(type, false) 与 FromDelegate.getDelegateMutability 后再处理这两种情况。

## 先收集契约，再检查前面的局部变量初始化

在 7ccbe8f 上，Shapes 所在的首组达到 74/75，Flow 为 32/47。Flow 的第 21–31 项中有七项契约误报，另四项用作阴性对照。新增公开测试先复现这七项。若依和 Guava 分别有嵌套调用和条件表达式作为局部初始化。

ContractInferenceInterpreter 第 55–63、439–489 和 751–773 行记录每个代码块的声明初始化表达式。只有新加入的候选契约会包入 SideEffectFilter。默认返回值的推断发生在转换前，因副作用被过滤的契约不能触发第二次默认推断。第 27 和 28 项仅移动初始化语句，前者没有契约，后者保留了之前的失败条件。

SideEffectFilter.toContracts 查询 SideEffectChecker.mayHaveSideEffects。赋值和自增可直接证明有副作用，无法解析的方法也会阻止契约。方法体、构造器和调用实参各自参与判断，lambda 与内部类声明的代码不会在创建时执行。可能抛出异常的前置检查即使标记为 pure 也需单独处理。单纯的字段自增语句和声明中的自增有不同的推断路径。集合的 size 由 SpecialField.COLLECTION_SIZE 对 Collection 或 Map 及其子类型的零参数实例方法识别。

4edf9e0 的公开测试为 19/19，Flow 从 32/47 升至 39/47，没有改变前一组的 74/75。另有四个不同的匿名类构造例子仍与 IDEA 不同。

## 匿名类的构造与执行时机

InferenceVisitor.walkMethodBody 跳过 CLASS、FIELD、METHOD、ANNOTATION_METHOD 和 LAMBDA_EXPRESSION。匿名类本身和它的初始化块不在跳过集合中。对照 Flow 第 32–40 项中，字段初始化的写入与方法体写入不影响外层方法的推断，匿名类的实例初始化块写外层字段则会影响结果。新增 stdio 用例在 4edf9e0 上复现四处差异。

PurityInferenceResult.fromCalls 调用 MutationSignature.fromCall。可解析的非默认构造器按调用处理。默认构造或找不到构造器时，只允许空参数表，按解析后的类和父类检查非静态字段、初始化块与实际构造器。SDK 的受保护构造器也会供子类使用。DataInterpreter.newOperation 将 NEW 记作 LocalDataValue，PuritySolver 在调用方代入被调方的效果时，接收者是新建局部对象的写入不向外传播。仍要证明被调构造器没有其他副作用。例如 JDK 21 的 TimerTask 无参构造器在 super() 后构造锁对象，第二次调用发生在新对象上，与 this 的父类初始化是不同的接收者。

再取 Creation 的 25 个独立对照。4edf9e0 仅有 12 个完整一致，未找到类型、写静态状态的父类、非字面量实例字段初始化和非静态初始化块等反例均需保留。接口的匿名实现使用 Object 作为实际父类。不能用是否写有空的类体来推定构造器纯度。

## 复核旧断言与匿名类中的使用位置

原样提取已有工作区测试 Round8Doc.java，保持查询行列，对 IU-263.8311.190 的 get_symbol_info 录制两次 asEnum，均为 _ -> param1 且 pure，无方法和参数的 NotNull。另用 Check 的十条对照区分有无提示文本、普通参数、类型参数、Class、Enum 上界以及 String。传给 requireNonNull 后返回原参数没有 NotNull，直接用参数调 length 再返回原参数则有两处。旧用例期望一处的注解数量与该版本实录不符。保留契约断言，改为核对本版实录的确切数量，另加十项验证。

原用例中的 ping 返回完整的 public final void ping()，无所属类标题和推断注解。JavaSourceInference.getInferenceMode 在静态分支后调用 isUnusedInAnonymousClass。匿名对象直接初始化变量（外层可有括号）且方法有父签名，或者类内的引用表达式实际解析到该方法时启用。不能把类外的链式调用、另一个重载、或工厂返回匿名对象当成类内引用。JavaDocInfoGenerator 第 775–779 行仅在所属类有非空限定名时显示标题，局部类同样没有限定名。16 条 Usage 对照覆盖了上述分支、方法引用和 lambda 内的引用，4edf9e0 命中 7/16。

## 对照原有 Sample.java

原样保留工作区测试 Sample.java 的包、导入、InvocationHandler 父接口和四个查询坐标，补查第 16 行有参的 create。IU-263.8311.190 的五份完整响应均与本次构造器推断改动一致。第 12 行的无参 create 委托给第 16 行的重载，后者直接调用无副作用的默认构造器。两个方法的契约分别为 ` -> new` 和 `_ -> new`，都带 pure 和 NotNull。maybeCreate 的 `null -> null; !null -> new` 同样带 pure，但无 NotNull。原测试有两处只断言了不含 pure 的短格式，现改为校验完整属性、属性间的不换行空格和唯一性。原有参数、换行、空返回段和接口文档断言继续执行。
