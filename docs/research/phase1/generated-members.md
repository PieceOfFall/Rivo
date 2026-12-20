# 源类的补充成员如何进入候选

IU-263.8311.190。上接[类成员表](class-members.md)。`PsiClassImpl.findMethodsByName`、`findFieldByName`、`findInnerClassByName` 进入 `ClassInnerStuffCache`。`checkBases=true` 转回 `PsiClassImplUtil`，下列为 false 时的局部查找。这里的类是 IDEA 发行包里的 Java PSI 与插件代码，不涉及启动工程。

## 当前类的两套列表

`ClassInnerStuffCache` 的构造器、字段、方法、内部类、record 组件和按名表各自使用 `getProjectPsiDependentCache`。调用者拿到非空数组的副本，空数组可以复用。`internMember` 在锁内比较类的 PSI 修改计数，变化时更换弱驻留表。它用于扩展与合成成员，不能跨修改代直接用地址判断等价。

| 种类 | 无名字提示 | 有名字提示 |
|---|---|---|
| 字段 | 自有字段再接提供器的全部字段。 | 自有字段表按名称保留首项。缺失才按名收集扩展并取首项。 |
| 内部类 | 自有内部类再接提供器。 | 名字为 null 报错。一般同名者可覆盖之前的项，`ExternallyDefinedPsiElement` 只能填空。未找到再取扩展首项。 |
| 方法 | `calcMethods` 在 18 收集提供器，枚举在 48、56 加入合成方法，67 合并成自有、提供器、枚举的顺序。 | `lambda$getMethodsMap$0` 先按名过滤自有方法，再在 24、45 处理两个枚举方法，最后 63 才追加同名提供器方法。 |
| record 组件 | 返回头部组件，缺头部返回空数组。 | 字段和访问器独立产生，各自有可导航的声明。 |

`EnumSyntheticMethod` 限有名字且非匿名的枚举。方法 `values` 另排除名字恰为 sealed 且支持 `SEALED_CLASSES` 的类。两者都是 public static，方法体、返回类型节点和文档为空，位置取枚举类偏移。`values()` 返回枚举数组。`valueOf` 的唯一形参名为 name，类型是项目全范围的 String，返回枚举并列出 IllegalArgumentException。相等性和散列取声明类与合成种类，`getSignature` 仍按方法及替换构造。

## 提供器边界

本构建 `lang.psiAugmentProvider` 在 `intellij.java.psi.impl.xml` 声明 `JShellPsiAugmentProvider` 与 `RecordAugmentProvider`，在 `intellij.lombok.xml` 声明 `LombokAugmentProvider`。`PsiAugmentProvider.forEach` 依实际扩展列表遍历，只用 `DumbService.isUsableInCurrentContext` 允许的实例。回调 false 可中止，取消继续抛，普通异常记日志。注册记录并不证明某个请求启用了相应模块或实际调用了某个提供器。

`collectAugments` 对返回的命名元素再按非空 nameHint 过滤，逐项验证有效性。无效成员记录到具体插件。`collectExtensionMethods` 另从实际调用位置拿候选，做有效性检查。两种路径的数据不能合在一个无位置的名字缓存中。

* `JShellPsiAugmentProvider` 覆写 `transformModifiers`。修饰列表的父为字段或方法且上级为 `PsiJShellRootClass` 时返回 public、static 集合，其他返回输入。这个提供器没有在此处创建新的同名方法。
* `RecordAugmentProvider.getAugments` 要求可扩展类并且是 record。方法分支排除已编译元素。字段分支没有该排除。类型不符则空。

## Record 的三个身份

1. `getFieldAugments` 对每个组件尝试创建 private final 字段。`getAccessorsAugments` 需要头部，在 91 用自有方法判断是否有同名无参方法。已存在就不再创建访问器，不检查其返回类型。否则在 103 尝试创建 public 的无参方法。两条路径都跳过缺类型或类型文本为 record 的组件，尾部省略号转数组文本，构建遇 `IncorrectOperationException` 则跳过对应成员。
2. `LightRecordField.getType` 和 `LightRecordMethod.getReturnType` 最终都读组件的类型，两者的 `getNavigationElement` 也读组件的导航元素。两种 PSI 的成员种类、签名和访问方式仍有区别。
3. 访问器处理完在 154 再尝试规范构造器。`getCanonicalConstructor` 要求类名，33 查自有方法中是否有紧凑或显式规范构造器。此查找可临时启用 alternative resolve。若都缺失，以类名、头部和组件赋值构建方法，在 116 创建，解析失败返回 null。169 设与类对应的访问修饰，缺修饰列表时默认 public。`LightRecordCanonicalConstructor` 的父、导航、名字节点和偏移来自类。其参数包装器按名称在最近类的组件表查找，找到则导航到组件，找不到沿用父类实现。

`JavaPsiRecordUtil.isCompactConstructor` 查构造器标志、排除 `LightRecordCanonicalConstructor` 并要求参数列表文本为 null。`isExplicitCanonicalConstructor` 则排除紧凑和 `SyntheticElement`，要求归属 record。`hasCanonicalSignature` 比较参数数目，再按位置把两侧的省略号类型各自转为数组，比较擦除类型。它在此步不比较参数名，和参数导航按名字回找有区别。

## Lombok 的两条入口

### 是否进入

`LombokAugmentProvider.isDumbAware` 读 `lombok.dumb.mode.enabled`。本构建 `intellij.lombok.xml` 为它和 `lombok.incomplete.mode.enabled` 注册的默认值均为 true。两参数调用中的 false 仅在组件加载前或找不到配置项时回退使用。慢速库检测的注册默认值为 false。具体覆盖顺序见[范围与配置](root-ranking.md)。`LombokLibraryUtil.hasLombokLibrary` 要求项目非默认且已初始化，并断言读权限。先查坐标 `org.projectlombok:lombok`，不在 dumb 状态且 `lombok.slow.jar.detection.enabled` 开启时才有递归的库根检查。后者在类根中找属于 JarFileSystem 且含 lombok 子目录的根，首次找到即停，以 `ProjectRootManager` 为缓存依赖。

`getAugments` 只考虑 Java 语言族的可扩展类以及类、字段、方法请求。库条件不成立时另有 `DumbIncompleteModeUtil.isIncompleteModeWithLombokAnnotation`。它要求 `lombok.incomplete.mode.enabled`、依赖服务处于未完成状态和 Java 语言本身。修饰列表可用注解文本前缀 `@lombok.` 命中。其余按类缓存，接受 Java 文件中引用文本以 lombok 开头的导入，或向外找类、自有字段和自有方法的全限定注解。

注解类型的方法请求先单独转 `LombokAnnotationProcessor`。`onParam_` 对应 Setter、EqualsAndHashCode、With 和 experimental.Wither，`onMethod_` 对应 Getter、Setter、With 和 experimental.Wither，`onConstructor_` 对应三个 ArgsConstructor 注解。同时比较注解类的短名和全名。有提示但不在配置中直接空，无提示遍历配置。普通成员路径排除注解、接口和编译元素。dumb 状态且尚未开启 alternative resolve 时，局部开启后调用 `getPsis`。

### 成员顺序

`LombokProcessorManager.getAllProcessors` 从偏移 8 到 355 取 45 个实例。`getProcessors(Class)` 按请求类名缓存，`Processor.isSupportedClass` 用精确相等。`getPsis` 按过滤后的原顺序追加各处理器产物。下表省去类名尾部 Processor，行号指完整列表的位置。

| 顺位 | 处理器 | 产生的 PSI 种类 |
|---|---|---|
| 1–3 | AllArgsConstructor、NoArgsConstructor、RequiredArgsConstructor | 方法 |
| 4–12 | Log、Log4j、Log4j2、Slf4j、XSlf4j、CommonsLog、JBossLog、Flogger、CustomLog | 字段 |
| 13–19 | Data、EqualsAndHashCode、Getter、Setter、ToString、Wither、WithBy | 方法 |
| 20–25 | BuilderPreDefinedInnerClassField、BuilderPreDefinedInnerClassMethod、BuilderClass、Builder、BuilderClassMethod、BuilderMethod | 字段、方法、类、方法、类、方法 |
| 26–29 | SuperBuilderPreDefinedInnerClassField、SuperBuilderPreDefinedInnerClassMethod、SuperBuilderClass、SuperBuilder | 字段、方法、类、方法 |
| 30–32 | Value、UtilityClass、StandardException | 方法 |
| 33–36 | FieldNameConstantsOld、FieldNameConstantsField、FieldNameConstants、FieldNameConstantsPredefinedInnerClassField | 字段、字段、类、字段 |
| 37–42 | DelegateField、GetterField、SetterField、WitherField、WithByField、DelegateMethod | 方法 |
| 43–45 | Cleanup、Synchronized、Jacksonized | `PsiElement`，不会通过上述三类的精确匹配 |

`AbstractClassProcessor.process` 要求找到注解、支持该注解变体、名字未排除、校验成功才生成。默认预估名字集合为空时不据此排除。`AbstractFieldProcessor` 在 record 上用 `RecordAugmentProvider.getFieldAugments`，其余取类内字段。`AbstractMethodProcessor` 取类内方法并显式校验注解全名。处理器被选择后还可因具体注解、已有声明、配置或校验退出。这个顺位表只证明调用顺序和分派条件。

### 从调用位置产生扩展方法

`LombokAugmentProvider.getExtensionMethods` 在 dumb 状态或项目无库时直接空。这里没有缺依赖模式的额外准入。`ExtensionMethodsHelper.getExtensionMethods` 限调用表达式，实际方法名须与提示相同。限定表达式不能为空，若是能直接解析到类的引用表达式也退出。

1. `collectExtensionMethods` 从内到外走上下文类，在 33 查各层 `lombok.experimental.ExtensionMethod`。注解 value 解析为类类型后收集到集合。按提供类缓存它的 public 静态方法，要求返回类型非空、有第一形参且该类型非基本类型。修改计数使缓存失效。
2. 名字通过后把接收者放在参数首位构造静态调用 PSI，使用原调用作上下文。取消重抛，构造的其他异常记日志后放弃。`createExtensionMethod` 在 168 解析泛型，192 判断适用性。若解析出适用的 `MethodCandidateInfo`，必须是当前检查的方法才生成，另一个适用目标直接淘汰当前项。
3. 未取到适用的方法候选时，239 才走接收者兼容路径。提取第一参数类型中实际使用的方法类型参数，以该形参与限定表达式类型及语言级别推断，只保留这些形参的替换。替换后的第一参数类型可接收限定表达式类型才通过。
4. 创建 public 的轻量方法，目标为接口时追加 default。替换返回值、从第二项开始的参数和异常类型。只重新附加替换后仍提及原方法类型参数的形参。267 设导航到静态实现，272 设归属为接收者类。各层在 150 用空替换签名去重并去掉接收者已有的可见签名，然后把该层加入总表。

## 对照位置

Rivo 基线 `76d1a4b` 的 `crates/java/src/lombok/mod.rs::lombok_members_named`、`lombok/builder.rs::lombok_builder` 和 `lombok/inspect.rs` 生成或消费源码投影。参见[调用树中组件与访问器的区分](../round10-calls.md)。需要分别保持成员声明、实际访问对象、源导航元素、类型和位置，不能用“导航到同一行”合并候选。此页未把 45 个处理器内部的生成和校验条件视为已逐项核实。
