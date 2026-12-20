# 源码字段初始化值是否可信

IU-263.8311.190。入口是[常量字段求值](constant-evaluation.md)的 PsiFieldImpl._computeConstantValue。这里只是决定能否采用源码初始化器的前置条件。JavaDoc 直接求某一字段的初始化表达式时，引用该字段和直接取表达式须分开处理。

## 提供器和注解

`PsiAugmentProvider.canTrustFieldInitializer` 从真开始。forEach 遍历当前上下文可用的扩展，第一个 fieldInitializerMightBeChanged 为真时写假并停止。取消抛出，其他 Exception 记 error。IU 的 lang.psiAugmentProvider 有 JShellPsiAugmentProvider、RecordAugmentProvider 和 LombokAugmentProvider，前两个沿用默认假。

1. Lombok 的 isDumbAware 取 lombok.dumb.mode.enabled。intellij.lombok.xml 将此键和 lombok.incomplete.mode.enabled 都注册为默认真，代码在找不到键时的回退才是假。即使扩展可用，fieldInitializerMightBeChanged 在 14 发现 dumb 也直接返回假。25 命中 lombok.Builder.Default 则返回真。
2. 36 查字段上的 lombok.Getter。普通路径经 owner.getAnnotation 或 hasAnnotation。依赖状态不完整且对应开关开启时，DumbIncompleteModeUtil 逐项看注解。缺名称引用或短名失败，名称本身或加 java.lang. 等于目标则成功，否则要求短名一致。文本为全名直接成功，其余限 Java 文件，要求导入列表里有对应按需导入、单个类导入或去掉末个名字后外层类的单个导入。
3. 49 读 lazy，默认假。PsiAnnotationUtil 先调用 JvmAnnotation.hasAttribute，按 getParameterList 的属性名找显式项。已存在才让 AnnotationUtil.getBooleanAttributeValue 调 findAttributeValue 和常量服务。PsiImplUtil 先经 AnnotationUtil.findDeclaredAttribute 取参数值，缺值时解析注解类，查同名声明的注解方法默认值。仅 Boolean 返回。此路径未调用 transformModifiers 的项目库检查。
4. 未启用 lazy 返回假。开启后通常返回真。特殊情形依次要求初始化器为方法调用、方法限定符为引用、119 解析到字段且其所属类存在。159、162 **直接返回** InitializationUtils.isInitializedInConstructors 对这个被引用字段和它自己的类的判断。该分支返回假时，原字段仍可通过此提供器的检查。

## 构造器和语句

`com.siyeh.ig.psiutils.InitializationUtils` 在 1 取 getConstructors。没有构造器为假，39 要求每个构造器都通过 methodAssignsVariableOrFails。每次新建方法签名集合，strict 为假，空方法体失败。块按语句顺序首个成功即返回真。严格模式才要求恰好命中一次。

* statementAssignsVariableOrFails 在 16 先问 ExceptionUtils.statementThrowsException。明确 throw 成功。语句块或同步块内有成功项即可，标签递归，if 两侧都要抛，do 看主体，while 要条件为真再看主体，for 先看初始化，再在真条件下看主体或更新。try 仅在无 catch 时先看 try 块，未通过再看 finally。switch 和普通表达式在该异常判断中不成立。
* 余下 break、continue、assert、空语句、普通 switch 标签为假。return 和表达式语句看表达式，表达式列表或声明中变量初始化式任一成功即真。同步块和普通块查主体，标签查所标语句。未识别语句为假。
* if 在 31 先查条件本身是否赋值，再于 49、74 用 BoolUtils 判断真假，去括号后仅比较文本 true、false，未知则两支都要成功。while 先查条件赋值，真条件才看主体。do 先看主体再看条件。for 依次看初始化和条件，条件为真再看主体或更新。缺条件不满足 BoolUtils.isTrue。foreach 只看被迭代值。
* try 先查资源变量的初始化器，任一成功即真。107 查 try，170 和每个 catch 的结果做与，最后和 196 的 finally 做或。严格模式才把 catch 判断换成 154 的 blockThrowsException。
* switch 先查选择表达式，无主体失败。遍历普通 PsiSwitchLabelStatement，末条是标签失败，记下 default 并重置本段命中。带标签 break 或未命中就 break 失败，普通 break 后清除命中。其余语句累积或，末条仍未命中失败。遍历完要求存在 default。这里按代码中的标签类型判断，不扩成通用穷举检查。

## 表达式与间接赋值

空、this、super、字面量、类对象访问和单独引用都失败。括号、转换、一元、instanceof 查内部操作数。数组访问先数组再下标，初始化列表和多元表达式任一项成功即可。三元先查条件，否则两支都要求成功。赋值表达式先查左侧内部赋值，再查右侧，最后要求左侧是引用且 resolve 的对象与目标变量相等。new 按参数、数组初始化器、维度依次查。

方法调用先查参数和方法表达式。94 resolveMethod，113 用空替换取签名，123 加入本次集合。重复即停。此处没有在返回时删除签名。之后才要求被调方法所属类等于调用处所属类，且方法为 static、private、final、构造器之一或所属类为 final。满足才在 239 沿相同集合递归进方法体。

Rust 对照 `crates/java/src/navigation/java_doc/comment/links/value.rs` 的 Evaluation::field。其嵌套字段路径检查种类、final 和类型，再看常量或初始化器，未见这套按提供器判断初始化器可否采信的调用。
