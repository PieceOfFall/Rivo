# 出向调用需要的类路径

## 首个分歧

复用 2026.3.1 IU-263.8311.190、Temurin 21.0.13.1 和 Java 17 源根。用 REA 和安装自带的反编译器核对 intellij.java.impl.jar 的 CalleeMethodsTreeStructure 及 intellij.java.psi.impl.jar 的 PsiMethodCallExpressionImpl、PsiReferenceExpressionImpl、MethodResolverProcessor 和 JavaResolveCache。归档 SHA-256 前缀分别为 decc532f5e71 和 894950f4c796，方法候选信息来自 intellij.java.psi.jar，前缀 7c83ea6712c7。

collectCallees 递归访问方法体内的子元素。普通调用解析方法引用表达式，构造调用解析构造器，方法引用单独解析。只有绑定到声明的目标才会进入树。复合限定表达式先解析变量、类型或包，候选选择使用调用点的实参和语言级别。结果再按目标合并引用。导入顺序不能决定无关字段能否占用某个调用的接收者类型。

对 ead1864 临时跟踪请求级解析视图，未改变输出。若依第 72 项，两个调用都已推导出 String 接收者和 java.lang.String 的 SDK 签名。加载完整编译单元的依赖用完 96 个类的预算，下一步需要的 String 声明没有名额，两个引用均未绑定。PetClinic 第 70、74、76 项也在接收者扩展前就用完了 96 个名额。第 70 项可以绑定 status()，也有其返回类型 StatusResultMatchers，但没有那个声明，isOk() 无法继续解析。

## 独立复现

[公开引擎用例](../../crates/engine/tests/analysis/calls/attachments.rs) 编译 [vendor](../../tests/fixtures/navigation/call-attachments/compiled/vendor) 到仅二进制的依赖，分析 [四个方法](../../tests/fixtures/navigation/call-attachments/local/Lean.java)。四种布局分别无额外导入、110 个无关类型放在实际依赖前、放在实际依赖后、94 个无关类型放在前面。每个类型用于独立的字段。IDEA 原始 16 个请求全部成功，同一方法四种布局的子节点、重载签名、计数和路径逐字一致。ead1864 仅 4/16 匹配，公开测试同样有 12 项失败。正反例包含 String 字面值、同名重载、带泛型返回值的链式引用、继承的可变参数方法、两次调用合并计数。

改为对出向目标的接收者和实参逐层解析。按调用者所属模块的编译路径查询，补入实际类型、静态导入的候选和父类型，按本次选中的返回类型继续。各层共用原有限额。其他工具的诊断视图保持独立。复测 16/16 完全一致，调用相关的 140 项引擎测试通过。6 个项目出向请求从 67/71 增至 70/71，含两端相同的两个错误。若依第 72 项、PetClinic 第 70 和 74 项恢复一致，第 76 项仍缺两个相连的调用。

## 泛型调用的适用性

再次追踪 PetClinic 第 76 项。按需加载后仅附加 12 个依赖声明，剩余 84 个名额。RestClient 相关目标全部恢复。此时 getStatusCode() 返回类型已正确绑定为 HttpStatusCode，assertThat 仍有 4 个候选。无界候选之外，分别要求 Throwable、Comparable<? super T>、AssertDelegateTarget 的候选在类型转换失败后全被保留为不确定，原因是只有实际类型在依赖视图中。

REA 核对同版 JavaMethodsConflictResolver.checkApplicability、MethodCandidateInfo.getPertinentApplicabilityLevelInner、InferenceSession、TypeCompatibilityConstraint、GenericsUtil 和 TypeConversionUtil。候选先检查适用性，再比较特异性。类型实参需满足替换后的上界，判断依据是可赋值关系。TypeConversionUtil 中两个类型都已解析时查继承关系和类型实参。一个已解析、一个未解析时，除 Object 等先处理的情况，不能将这次失败当作适用。两个均未解析时才另有文本比较分支。SDK 类型是否可知取决于调用者 Java 版本的类型表，是否附加了 SDK 导航源码和这个判断无关。

对照 [Checks](../../tests/fixtures/navigation/call-attachments/compiled/types/Checks.java) 的无界、接口、Comparable 和 Throwable 重载，16ab9d6 的公开测试 10 个方法中 7 个失败。附加 4 个移除中间父接口的请求、12 个含装箱与 SDK 类型的请求和 12 个移除上界声明的请求。包括缺失依赖的项目在内，IDEA 仍可选择唯一适用的方法，合计 38 项均有返回。Rivo 仅 3/38 与 IDEA 完全一致。

Java 类型转换已失败、且至少一侧有可识别声明时按上界不满足处理。SDK 查询使用调用处的版本，平台继承表本身不完整时保留不确定结果。复测 38/38 完全一致，公开的 10 个方法全部通过，PetClinic 第 76 项也已恢复。

## 替换后的上界与委托调用

0334aa1 的六项目出向回放仍为 70/71。PetClinic 第 76 项恢复，Jackson 的 `MapProperty.getContextAnnotation(Class<A>)` 却丢失了 `BeanProperty.getContextAnnotation`。形参中同名的 A 分属两个不同方法。调用点传入的是带有自身上界的类型变量，不能把它当作未解析的类。另录的 [Variance](../../tests/fixtures/navigation/call-attachments/local/Variance.java) 有 7/17 选错重载，原因是当前转换检查只走到 Comparable 就返回了，忽略了它的实参。

同版 TypeConversionUtil.isClassAssignable 先获取从派生类到目标类的类型替换，再由 typeParametersAgree 核对替换后的每个参数。typesAgree 对普通实参使用相等关系，对 extends 沿上界、super 沿下界判断可赋值性。原始类型能否通过另受未检查转换约束。以 Comparable&lt;? super T&gt; 为例，Comparable&lt;Object&gt; 可以满足上界；Comparable&lt;String&gt; 对一个无关的自定义类型则不成立。正反例含递归上界、父接口转发、类型参数相反的同一接口、Java SDK 类型和原始类型。

[Bridge](../../tests/fixtures/navigation/call-attachments/local/Bridge.java) 进一步固定了类型变量的归属。完整实录中，调用者与被调用者声明了同名或不同名的类型变量、类型变量有依赖或交叉上界、上界递归引用原变量的 10 项均解析到接口方法。两个具体类型对照也解析成功。0334aa1 只保留了两个具体类型，需要按调用方声明查上界，同时保留内层类型变量的身份。

实参验证按调用点的 Java 版本解析。有界变量按自己的声明展开，交叉类型逐项验证。比较参数化上界时，将继承链上的实参投影到目标父类型，再按实参的变型验证。递归深度和访问总量均有限制。再次逐字比对，上界与缺依赖 38/38、委托 12/12、泛型实参 17/17、导入顺序 16/16。六项目的出向请求为 71/71，其中双方都返回相同错误的有两项。引擎分析集仍有一个已有方法引用用例失败，需单独处理调用点目标接口。

## 目标类型依赖

引擎公开接口测试 `dependency_checks::hierarchy::method_references_load_the_nested_target_interface_even_without_an_invocation` 用只有二进制的 Storage 暴露了另一个分歧。按操作数收集时，`storage::fetch` 有接收者而没有实参列表，`Storage.Reader` 没进入绑定视图。调用树缺失 fetch(String)，decode(int) 的计数也从三个降为两个。

用 REA 和同一安装的反编译器核对 MethodReferenceResolver、PsiMethodReferenceExpressionImpl 和 LambdaUtil。解析器先取目标函数式接口，解析泛型替换、接口方法的签名和结果类型，再按限定符种类处理接收者和候选。LambdaUtil 从声明、赋值左侧、强制转换、实参位置、返回语句和上层 lambda 等位置推导这个接口。接口自身可以来自编译依赖，绑定前不能要求已经能读到它的单抽象方法。

同样的源码在 IDEA 上固定了 8 个请求。7 个有效上下文及 1 个非函数式目标的反例从 1/8 提升至 8/8。新实现复用解析器的目标类型推断，收集接口及描述符依赖，遇到嵌套目标先询问外层声明。保留原来对 fetch(String)、decode(int) 三次、decode(String) 一次的断言，并补充 [上下文对照](../../crates/engine/tests/analysis/dependency_checks/hierarchy.rs)。

## 方法句柄的入向引用

对 Guava 第 185 项和 Commons Lang 第 189、193 项分别展开至 1000 个子节点，单进程连续三次输出逐字一致。JDK 21 的 ObjectMethods 在静态初始化中给 Object 的三个实例方法创建句柄，调用树以该类为引用者。CallerMethodsTreeStructure 排除 Javadoc 引用，因而同一文件顶部的链接不应计入。对同版本 JavaReflectionReferenceContributor、JavaLangInvokeHandleReference、JavaReflectionReferenceUtil、CallerMethodsTreeStructure、JavaCallReferenceProcessor 以及 KotlinCallReferenceProcessor 和 KotlinCallerTreeStructure 的字节码复核发现，方法句柄名称是字面量引用。Java 处理器会继续交给扩展处理器，后者可以按成员或其包含类记录调用方。

Java 插件要求工厂属于 java.lang.invoke.MethodHandles.Lookup，方法名来自第二个实参。findVirtual 和 findSpecial 查实例方法，findStatic 查静态方法。按类及其继承成员查找同名候选后，只有多个候选时才尝试从 MethodType 还原包含返回类型的完整签名。有签名却没有匹配项时解析失败。签名不可知时保留候选顺序的第一项，这个行为必须限制在只读兼容查询里。静态信息不够时不能据此做改写。

[独立工程](../../tests/fixtures/navigation/call-handles/handles/Samples.java) 的 10 项请求只有两个出向查询和一个私有成员的反例匹配。基础类和子类的入向查询都返回九个引用方。对子类的查询中，直接以子类为目标的查找同时被方法及其最深父声明命中，计作两次。字符串常量、静态性相反和返回类型不匹配的重载均无引用。

第二轮把直接工厂调用、局部 Lookup、局部 Class、Class.forName、局部 MethodType、Class 数组、List.of、嵌套 methodType、重复引用和自定义同名工厂加入 [同一工程](../../tests/fixtures/navigation/call-handles/handles/Samples.java)。第二组原有 1/8，新增读写分离的签名解析后分别为 10/10 和 8/8。只读调用树复用编译上下文解析工厂所属类，未绑定签名不会作为重构依据。语法缓存的序列化布局随之更新。

### SDK 端的验证

Temurin 21.0.13.1 的 ObjectMethods.java 第 92 至 97 行对应类初始化器中三个 Lookup.findVirtual 调用。javap 核对常量池中的声明类型、方法名和 MethodType 工厂的描述符。SDK 索引原有的反射引用只记录 Class.getMethod 和 getDeclaredMethod，无法产生这三个引用。另加公开引擎测试，检查覆盖 Object 方法能找到该类一次，无关重载不能找到它。保持查找方法和实际调用分开。

进一步逐条核对发现，两个 findVirtual 的第三个实参用 methodType，hashCode 的实参却是 fromMethodDescriptorString。初版跟踪中，前者可读，后者在偏移 179 返回空。JavaReflectionReferenceUtil 的 SIGNATURE_MAPPER 不会执行这个工厂或解释其字符串。新录的重载和非重载对照确认，不论描述符内容是否碰巧匹配某个重载，该表达式的签名都不可知，IDEA 保留第一项。解析 SDK 时只静态验证被调类、方法描述符、操作数及控制流，区分未识别签名和根本没有引用。SDK 索引版本同步更新。复测 SDK 的覆盖及同名重载成功，方法句柄、常规反射和重命名相关用例 10/10。

## 私有方法的搜索范围

第三组方法句柄请求的唯一差异是声明类内的私有方法。REA 核对 PsiMethodImpl.getUseScope 和 PsiImplUtil.getMemberUseScope。私有成员一般以顶层类建立 LocalSearchScope，无顶层类时使用所在文件。局部类和匿名类有提前返回的作用域分支。对 [两个顶层类、一个嵌套类](../../tests/fixtures/navigation/call-handles/Owner.java) 的三个请求，IDEA 分别返回 6、1、2 个调用方。包含外类与内类之间的相互引用，排除同文件另一顶层类。Class.getDeclaredMethod 和 getMethod 的字符串引用在该只读视图中均可出现。旧逻辑对私有成员一律排除，0/3 一致。

顶层类比较与文档可见性复用同一实现。反射查询继续区分只读搜索和真实运行时匹配。四个工程共 29 个调用树请求（10、8、8、3）均逐字一致。反射、重命名及文档访问回归共 36 项通过。

## SDK 调用方归属

另建仅含一个类的工程，声明 hashCode()、hashCode(int)、equals(Object)、toString() 四个方法，分别取完整一层。IDEA 返回 128、0、351、630 个子节点。恢复 SDK 句柄后，Rivo 分别为 131、0、355、618。各自的缺失与多余节点和 Commons Lang、Guava、PetClinic 同类。SDK 句柄本身已经三项均出现，hashCode(int) 不含该项。需要分别核对接收者、声明位置和示例代码，不能把计数相同当作验证通过。

## 方法引用的限定符

逐个核对 SDK 的五个普通源码调用方，缺失的都是 Type::toString 的未绑定引用。REA 复核同一版本 PsiMethodReferenceExpressionImpl.getQualifier 与 getQualifierExpression，限定元素可以是类型元素或者表达式，只有后者有表达式类型。CallerMethodsTreeStructure 从限定表达式取接收者类，取不到则回退到已解析方法的声明类。JavaCallReferenceProcessor 对有表达式限定的父方法搜索还要检查类型及同签名的实际实现。

[限定符对照](../../tests/fixtures/navigation/call-qualified/Calls.java) 分别使用继承同一父方法的兄弟类和接口。在 Target.describe、Custom.describe 的入向树，Sibling::describe 都出现，s::describe、s.describe()、this::describe 和碰巧与类型同名的参数 Target::describe 均不出现。Right::name 出现在 Impl.name 的树中，Right 类型的实例调用和绑定方法引用均不出现。修复前 3/6 一致。一个未限定的继承调用在字段初始化器内，IDEA 将其归到字段，另一个归到方法。

区分方法引用的限定符后，六个请求全部一致。SDK 单类工程的 toString 从 618 增至 623 个节点，新增的五个均为 IDEA 也给出的类型限定引用。尚缺十个 Javadoc 示例中的合成节点，另多三项。

## 调用者为字段或初始化块

REA 复核 CallHierarchyNodeDescriptor.getEnclosingElement 和 JavaCallReferenceProcessor.process，查到引用后按实际所属成员合并。JDK 21 Main.MemoryClassLoader 的非静态 PROTOCOL 字段中存在无显式接收者的 hashCode()，在编译结果中被移到构造器。独立工程与两个 Commons 查询都将它归到了构造器，IDEA 列出字段名。逐层追踪发现，SDK 虚方法父声明的搜索有这个调用，恢复来源时却把父声明分支的输入固定为空，未访问该文件。旧的 SDK 来源缓存只有方法编号和是否为父声明两个维度，同一个父方法在不同项目中可有不同的候选调用者。归属恢复还需要校验本次候选初始化器及计数。

按实际 SDK 方法编号和使用次数缓存初始化器输入，独立工程与 Commons 两棵完整树均恢复该字段，不再显示其构造器。引擎调用及依赖层级回归 155 项通过。

## 编译时声明与限定表达式的区别

继续用单类工程的四棵完整树逐项比对。JDK 21 的 hashCode 有三个多余调用方，equals 少一个、多五个，toString 除示例代码外多三个。按 Class 文件常量池的 owner 筛选不够。例如 SeedGenerator 的匿名实现中 ex.hashCode() 的 owner 为 Object，IDEA 取到的表达式类型却是 Exception。Http1Request 的实例字段使用 this::toString，也以 Object 为二进制目标。复核上节 JavaCallReferenceProcessor 及 CallerMethodsTreeStructure 的限定类型检查，凡有表达式的地方需要先恢复这个类型。

记录源 AST 到字节码候选之间的各层结果。第一类是已解析成完整嵌套类名的表达式，SDK 源文件表只有顶层类，类型声明查找提前终止。正例为 SplitConstantPool.findPrimitiveEntry 的 ce.value().equals(val)，反例包括 Types.HashCodeVisitor.visitClassType 的 t.tsym.flatName().hashCode()。第二类是 record 的组件字段，REA 复核 LightRecordField、LightRecordMethod，它们共享组件的类型和导航目标，分别用于字段和访问器。第三类在调用者关联阶段就丢失类型，涉及匿名类、局部构造器和字段初始化器。仅在 JVM 的接收者上应用过滤无法恢复这几种源语义。

[record 独立工程](../../tests/fixtures/navigation/call-record/Calls.java) 使用带上界的泛型组件。IDEA 的三棵入向与六棵出向树中原先只对上两棵。组件可以通过当前对象、this、同类另一个实例、内部类读取，形参遮蔽仍优先，Box<Child> 实例的成员绑定到 Child。显式访问器调用还会产生单独的 item() 节点。

在成员解析中将私有字段和隐式访问器都关联到对应的 record 组件，保留接收者的类型实参并应用私有成员作用域。三棵入向和五棵字段出向的公共接口断言从 inside() 缺失到全部通过。第九个请求另需处理隐式访问器在树中的表示。

REA 复核 CalleeMethodsTreeStructure 中的方法调用解析与方法体遍历。LightRecordMethod 仍是方法，源组件是它的导航目标。再录五个请求，直接按 chain.Box.item 选择报找不到 callable，按父节点的 treePath 进入 item() 则返回当前文件的叶节点，深度为 2 时也不展开成 record 构造器。Rivo 把所有带参数序号的定义排除在调用树外，五个请求只有两个一致。

调用层级单独携带访问器的 record 和组件序号。树路径按方法显示，位置沿用组件，保留方法体为空的语义。直接搜索、展开和路径回读的公共入口测试通过。

对 SDK 调用，限定类型收集与首次解析使用同一份运行时类名表，按二进制嵌套类找到顶层源文件。缺少直接声明对应关系时，用 LineNumberTable、源文件、类和成员种类恢复调用位置。匿名方法还核对名称、参数个数和唯一性，实例初始化器可同时出现在多个构造器。这里的行号只用于关联，接收者仍由 Java 解析器确定。两个词表索引、invokespecial 位和行号放入同一 64 位值，单条 JVM 调用仍为 16 字节。升级磁盘索引版本。单类工程中十二个已定位的遗漏和多余节点，修复前公开工具测试列出十二处，修复后全部通过。树的其余部分需要独立复测。

## Javadoc 示例的调用者

e2da17e 六项目原始请求从 139/144 到 141/144。独立完整树前三棵 128、0、351 项全部逐字一致，第四棵仅少 10 个 Javadoc 示例。record 两组 9/9、5/5 全部一致。Commons 的两棵完整树中，子节点 140 和 137 项均一致，前一棵根位置仍不同。Guava 的 equals 首屏已相同，完整 392 项中有一项同名匿名方法合并后的文件位置不同。

REA 复核 JavadocInjector、JShellParser、JShellElementType、PsiJShellRootClassImpl 和 PsiJShellHolderMethodImpl。Java 示例的注入文件按 JShell 语法解析。顶层变量成为字段，语句或表达式进入合成方法，导入不占用方法编号。类与方法的计数器分开，从零起按实例创建顺序分配。原始 IDEA 进程里 Guava graphs 的类号为 39，新进程为 21。PetClinic 的一个方法号从 42 变为 37。同一进程内重查时编号稳定。原始逐字比较保留此差异。

[两个示例](../../tests/fixtures/navigation/call-snippet/Examples.java) 用同名重载、派生类、lambda、单独语句及两个反例核对。首个请求有 7 个调用节点，其中 6 个为示例，重复调用合并到 combined 字段。其他三个方法各出现一次。text 示例和普通 code 标签均不参与。六个请求原先均不一致。

在 MethodHandle 的两段 Java 示例中，以 MethodHandle.invoke 返回值为接收者的十次 toString 分别进入十个语句节点。StringWriter 的三次调用通过具体类型解析，不出现在本次 Object 重写搜索中。初始 Rivo 完整树只有 620 个调用者，十个 JShell 节点均未出现。SDK 中的注释不会生成调用指令，必须在源码扫描环节保留候选并进行同样的语义解析。

## 同一限定名下的源码与库方法

Commons 的 31 个根请求加四次换序，Fraction.hashCode 和 Range.hashCode 都指向编译文件，ConstantInitializer.hashCode 指向源码。前两者有同名字段。再建同名类分别在两侧、单侧或都不声明同名字段的对照，IDEA 在该工程中也会直接选中库类。另测两个不同包下各有同名类，普通短名保留歧义，能找到只在库或只在项目存在的方法。不能按是否有字段猜测类来源。

REA 复核 JavaFullClassNameIndex、JavaFileManagerImpl、ProjectAndLibrariesScope.compare 和 JavaQualifiedNameProvider。第一步按全名索引取类，在该构建里源码与库之间的 scope 比较为零，保留索引先交付的类。取得类后同名字段优先。字段不能作为本次方法根，后续仍走 GotoSymbolModel2。DefaultMethodNavigationContributor 用按名称处理方法的索引，不会因项目里已有同名类删除全部库方法。DefaultChooseByNameItemProvider 对同名候选使用模型或位置比较器排序后，MCP 按身份保留首项。Rivo 原先在加载候选前就删除项目同名库类。无法从工程内容还原 IDEA 的 VFS 分配顺序，首次限定名查找暂保留项目先到的稳定次序。

对照语句和字段索引共享解析与分派判定。JDK 源码沿用首次调用索引扫描，记录注释内的候选标识符和文件序号，在命中后才解析完整文件及示例，并剔除源宿主的普通执行引用。独立工程的公开断言中 MethodHandle 示例由 0/10 到 10/10，普通工程的六个示例请求及路径回读通过。

## SDK 限定类型查询的解析开销

e2da17e 的 Guava 调用组冷启动 CPU 采样共 3,292 个样本，其中 1,521 个在 parse_call_source 的调用栈。PetClinic 占比 32.0%，Commons 占比 8.5%。REA 复核 JavaLightStubBuilder.isCodeBlockWithoutStubs 和 CodeBlockVisitor。IDEA 可以按词法判定跳过不产生桩的代码块，遇到局部类、匿名类、注解、lambda 和方法引用等则保留结构。限定类型查询只访问一个方法名，不对外暴露临时文件中的局部编号。实验只用于这些查询，保留完整候选方法体、所有声明、行号和原始字节位置。有歧义时使用原解析器。基准为未裁剪的同一版本，需逐项比较完整请求。

## 同名源码和编译类的引用

沿用上述构建和 SDK。将四个 Java 17 类各以项目源码和未附源码的 JAR 形式加入同一模块。分别让两处、仅项目、仅 JAR 或两处均无同名字段。每个类取三个方法的双向一层树，共 24 个请求。这次 IDEA 的根全部来自 JAR。对照 `Both.amount`，项目调用者计入入向树，出向树没有借用项目代码。另一个委托方法的入向树包含该类源码内的两个方法和文件外的一个方法。72eefe5 中选中前者的编译声明后却没有调用者。遇到同名源码和编译类，按唯一类型取类的步骤同时丢掉了限定类型和声明的继承链。

REA 核对 PsiManagerImpl.areElementsEquivalent、ClsMethodImpl.isEquivalentTo、PsiClassImplUtil.isClassEquivalentTo、isMethodEquivalentTo、compareParamTypes 和 MethodTextOccurrenceProcessor。归档 SHA-256 前缀分别为 178a9422569c、894950f4c796 和 b104b8fb2650。索引内同限定名的源类和库类可等价。方法还要比较名称、参数个数、数组层数和类身份，类型变量需比较名字、位置及上界。返回值和普通类型实参不参与。方法引用先做直接匹配，非静态方法再做覆盖检查。声明自身的继承链和方法体仍来自选中位置。用有重载、静态方法和 Object 覆盖的独立工程验证，并保留原先签名选择、候选歧义和只读隔离断言。

在仅源码含额外重载的对照中，IDEA 和原版 Rivo 均对 `amount()` 给出两条相同的歧义提示。一边的 JavaQualifiedNameProvider 标识带参数而另一边不带，不能在候选收集时按显示名称合并。静态 `read(int)`、覆盖方法 `hashCode` 的 JAR 根都缺少调用者。两处重载相同的公开接口测试也在 JAR 根 `fee(long)` 没有调用者处失败。

### 可见性取决于引用实际绑定的声明

7310d4c 的普通 lib 目录对照通过，但将 JAR 仅加入模块 TEST 依赖后，Commons 的 Fraction.hashCode 恢复为 137/140。三个缺口都来自项目生产源码。增加独立模块测试，两个类放在测试 JAR，仅一个也有生产源码。现场回放四个入向请求。IDEA 对同名类的方法同时返回生产和测试源码，对仅有编译类的普通方法只返回测试源码。两类的 hashCode 均列出两处通过 Object 调用的方法，专用接收者只计入对应类。

REA 复核 CallerMethodsTreeStructure、JavaCallReferenceProcessor 和 MethodReferencesSearch.SearchParameters.getEffectiveSearchScope。所选声明与各最深父声明分别发起引用搜索，搜索范围与被搜索声明自己的使用范围取交集。原有模块校验只发生在按调用者合并之后，一律要求调用方能在编译路径找到根 JAR，丢失了合法的源码等价声明和父声明引用。检查实际绑定的声明应发生在按调用者汇总之前。不能对生产代码整体开放测试依赖。

e1f3a52 按实际引用绑定的声明检验可见性，独立的四个 TEST 范围请求全部与 IDEA 相同。Commons 两个扩大分页的结果分别为 140 和 137 个调用方，类型、层次、位置和顺序均一致。六项目主录制的 Commons 第 189 项恢复一致，其他请求没有丢失。另一个改变普通归档和源码虚拟文件顺序的对照仍只有 8/24 项吻合，没有并入六项目主表，也没有按文件名或路径重排候选。

## 仅为名称搜索读取 SDK 附件

在 4edf9e0 的工作区回归中，sdk_calls::parents::qualified_calls_keep_the_full_hit_and_filter_overrides_from_the_short_name 触发了 search_symbol 的 partialResultReason，额外一次冷缓存仍有同样问题。独占重测通过。将同样的 16 个请求和 6 个源文件固定下来，调试构建采样 4,047 个 CPU 样本，parse_library 占 37.1%，members::disk::build 占 34.0%。前者有 10.6 个百分点来自 owner 扫描位置。未截断的 toString 查询为 395 项，涉及 231 个路径。

[源码镜像](navigation/index-and-mirrors.md)中 ClsClassImpl.getSourceMirrorClass 从顶级类、再从直接嵌套类匹配，ClsMethodImpl.calcSourceMirrorMethod 再比较名称和形式参数。此阶段不消费方法体中局部声明、引用边、合约或 FindSymbol 的遍历序号。保留源码包、导入、父作用域、类型参数首界和完整声明范围。对 SDK 的搜索视图单独缓存，不允许查询其他工具时复用不完整的视图。用现有 JavaLightStubBuilder 省略条件及真实 Java 语法节点对候选范围二次验证，特殊词法和无法确认的范围保留。内容过滤不可以影响成员是否匹配、层次、位置、排序和错误状态。
