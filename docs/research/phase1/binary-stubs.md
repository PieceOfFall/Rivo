# Java class 到 PSI 声明树

IU-263.8311.190。输入是[类文件分派](classfile-psi.md)选出的 Java 字节码。本页沿 `ClsFileImpl.buildFileStub` 追两次访问。后续分析用的是按这些规则产生的成员，再由类缓存、声明处理器和用途范围筛选。数字为相应 JVM 方法内的偏移或明确指出的访问位。

## 第一遍先记录重建所需的信息

`StubBuildingVisitor` 构造时调 `FirstPassData.create`。若是 FileContentPair 则直接拿 reader，若是虚拟文件则读字节，I/O 失败或无 reader 使用 NO_DATA。`fromReader` 用标志 4 遍历。捕获 Exception 后仍使用已得到的信息。

* 记录顶层 JVM 内名。InnerClasses 中 outerName 和 innerName 都非空才写映射，保留 static 位。收到 PermittedSubclasses 中任何一项就将 sealed 置真。源文件名以 .groovy 结尾且有基名时禁用对内部类表的完全信任，大小写不敏感。
* record 才建立可变参数构造器描述符集合、规范构造器描述符缓冲及自动生成方法集合。按组件次序拼类型描述符并跟踪末组件，闭合为返回 void 的构造器。只有该描述符命中带 ACC_VARARGS 的构造器时，末组件才按可变参数处理。
* record 的 `equals(Object)Z`、`hashCode()I`、`toString()Ljava/lang/String;` 先按名称和精确描述符取枚举。还要在该方法遇到同名 invokedynamic，bootstrap 句柄名为 bootstrap 且所有者是 `java/lang/runtime/ObjectMethods`，才记入自动生成集合。用户手写同签名方法不能仅凭名称被删掉。
* `toTypeInfo` 命中普通项按存储名字建引用。首次遇到字符串形式的内部类则递归解析其外部类，禁止该递归的常规猜测，并将原条目升级为含外层 TypeInfo 的条目。未命中、含美元号、非当前顶层且允许猜测或不信任内部类表时，用 `GUESSING_MAPPER`。否则仅把斜线转点并写入普通条目。猜测从简单名第二个字符起，只替换非末尾且后面不是美元号的美元号。`java.dont.convert.digits.after.dollar.name` 在 Java PSI 描述符中默认 true，紧跟数字也保留。最后再把斜线转点。

## 第二遍的类和嵌套关系

1. `visit` 把父表传入的访问位和 class 头访问位按位或。匿名和局部类不提供完整限定名。若传入的短名确为 JVM 名的后缀则优先采用，否则取类型短名或传入值。158 打包弃用、接口、枚举、注解、匿名、局部、record 等 stub 位。174 从第一遍取得 sealed。只有父为文件且 JVM 名含包路径才产生非空包声明。
2. 288 创建类，再建修饰符列表。package-info 把后续的注解收集改到包声明的修饰符。record 建头节点。364 优先读泛型签名中的类型参数、父类和全部接口，接口解析得到 null 抛格式错。格式异常后 437 退到无类型参数、原始父类和接口。451 建空的类型参数列表，内容在结束时填入。
3. 接口把接口数组放 extends，注解接口排除 `java.lang.annotation.Annotation`，implements 为空。普通类按类型写父类，但 enum 的 java/lang/Enum、record 的 java/lang/Record 省略，空列表本身仍生成。接口数组进 implements。`visitSource` 保存 SourceFile。`visitEnd` 先安装类型注解，44 填类型参数，77 按出现顺序生成 permits（仅有条目才建）。
4. `visitInnerClass` 一般略过 synthetic，名称以 outerName 加 `$Trait$` 开头的例外。匿名以缺失 innerName 判断，非匿名且缺失 outerName 为局部类。两名都存在且内名以前缀匹配时，从 JVM 名去掉 outerName 与美元号得到文件后缀。缺少任一时，当前类自身或无美元号直接退出，否则按最后一个美元号拆分，匿名还将尾部当短名。若父为文件却在普通命名分支识别到自身，或顶层收到 `visitOuterClass`，抛 `OutOfOrderInnerClassException`。
5. 只对重建出的 outerName 等于当前内名者，在 241 找同目录内部文件，287 递归调用新 visitor。`ClsFileImpl$1.accept` 仍用 261，内部遍历的 Exception 记日志后返回，不整批放弃同级类。父子层各做自己的第一遍。建出匿名或局部 stub 后还需区分后续成员 API 是否暴露它们。

## 字段、组件和修饰符

* 共同可见性按 private、protected、public、包级的顺序取首个，再合并 static、final。类加 abstract。字段加 volatile、transient。方法再加 synchronized、native、strictfp 和 abstract，若非 abstract 且为非 static 接口方法则加 default 位。这一步并未额外排除 private。
* `visitRecordComponent` 要求存在头节点，按第一遍确定 ellipsis，建组件及空修饰符列表。`visitField` 对 synthetic、空名字及 record 中访问值**恰好**为 18 的字段分别在 11、17、37 返空。字段 stub 还记录 enum 常量和 deprecated 标识。字段与组件都先解泛型签名，格式错才读 descriptor，数组逐层包装。
* 常量非空才建字段初始化文本。`constToString` 区分字符串、字符转义、布尔、字节、短整型、长整型后缀 L、按目标类型解释的整数、有限浮点、正负无穷与 NaN 的除法文本。数组按下标递归并以大括号包裹。仅在注解值语境把 ASM Type 写作带维度的类字面量，未知值写 null。

## 方法与构造器

`visitMethod` 的退出次序对可查成员数有直接影响。

| 位置 | 条件或产生的数据 |
|---|---|
| 25、48 | synthetic、名字为空或静态初始化方法直接退出，匿名类再排除构造器。这里没有单独按 bridge 位过滤 |
| 86、108 | 枚举的 values 描述符以 `()` 开头、valueOf 描述符以 `(Ljava/lang/String;)` 开头时省略，不再要求某个返回类型 |
| 115、122 | 第一遍确认是自动生成的 record Object 方法时省略 |
| 210、281 | 先解泛型签名。类型参数之后必须有左右括号，按次序读各参数、返回类型、以 `^` 开头的异常。原始异常表非空且签名无 throws 或原始项更多时整表替换。捕获格式错才从描述符和异常表重建。只有成功解析签名才置 hasSignature |
| 371、380 | 构造器名取类名。父为类 stub 且类未标 static 才是非静态内部类。名称以 `_closure` 开头且唯一父类为 `groovy.lang.Closure` 的情况单独排除 |
| 471、506 | 只在没有成功的泛型签名时截参数。枚举构造器前两项必须确为 String 和 int 才移除。非枚举内部类构造器有参数才移除第一项 |
| 592 | 可变参数只把最后一项换成 ellipsis。建立参数列表，初名自 p1 递增，带自动命名位，每项各有修饰符列表，之后才建 throws 列表 |

成员结果还依赖方法访问器的名字、参数注解和类型注解写入。尤其参数列表已截取的个数、声明注解下标的偏移和局部变量槽号的偏移分别计算，不可共用一个计数器。

## 模块

`ModuleStubBuildingVisitor` 从模块头的 32 位取 open，转换为 8192，另读 `ModuleResolutionAttribute`。requires、exports、opens 排除 synthetic 或 mandated，requires 将 32 转 16384、64 转 8。uses 和 provides 直接累积。包、服务、提供者名只把斜线转点。`ModuleStubBuilder.build` 对结果二次检查加锁，先构造模块及修饰符，再按组追加 requires（逐项带修饰符）、包可见性、uses、provides（含 WITH 列表），最后将模块注解附到修饰符。每组内保留收集顺序。普通类与模块在建树时已经分流。

## Rust 位置和待核实处

`76d1a4b` 的 `crates/classpath/src/classfile/owner.rs` 中 `enum_helper` 已按上述描述符前缀判断。`Visits::method` 先解泛型再回描述符，另用 `Member` 拆隐藏参数并记录访问数。`classfile/view.rs` 在声明和图视图中读不同的属性，`catalog.rs` 的模块过滤又早于这些方法。逐项核对时还需追踪泛型语法、注解路径、名字信息、成员缓存的进一步合成和 SDK 字节码选择。此处未改变这些分支。
