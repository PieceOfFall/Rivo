# 签名中的注解

IU-263.8311.190 的 AnnotationDocGenerator、JavaDocInfoGenerator、JavaDocInfoHtmlPrinter 及帮助地址实现。上游[注解收集](annotation-lookup.md)、[推断来源](inferred-annotations.md)，下游[声明](javadoc-declarations.md)和[签名](javadoc-signatures.md)。以下偏移为对应方法的 JVM 指令。

## 来源与放置位置

1. `AnnotationDocGenerator.getAnnotationsToShow(PsiModifierListOwner)` 创建本次独立集合，20 调 `AnnotationUtil.getAllAnnotations(owner,false,null)`。三参数重载打开 withInferred。按修饰列表自身、外部、推断的顺序合并，当前调用不查上层 owner。类和 Java 模块保留全部来源，其他声明排除可用于 TYPE_USE 的非推断注解。AnnotationTargetUtil.isTypeAnnotation 要求 findAnnotationTarget 返回 TYPE_USE，未解析给 UNKNOWN。
2. `getAnnotationsToShow(PsiAnnotationOwner,context)` 在 31 将类型形参送声明重载，56 将修饰列表送父声明。其他类型从 69 的 owner.getAnnotations 独立筛选。若是数组，99 取上下文变量类型或方法返回类型，108 与该数组 equals 时，在 118 先取声明集合中的推断型 TYPE_USE，再接类型自身结果。两个集合各自过滤。
3. JavaDocInfoGenerator.generateAnnotations 在 58、66 可按调用参数去掉推断和外部项。77、84 无论此开关如何，都把上下文类型为数组的推断 TYPE_USE 从声明处移走。115 生成单个注解，125 追加不换行空格，按 splitAnnotations 决定再加 LF。方法定义、类、字段、模块打开分行，方法签名的形参关闭分行。
4. generateTypeAnnotations 只在要求前置空格且列表非空时 32 先加不换行空格，102 用 JavaDocShort 格式，141 每项后再加一个。多维数组按外到内顺序查各维度。

## 可见性与重复项

`forAnnotation` 在 28 取 nameReference，缺失跳过。构造器 resolve 并保留目标类，IndexNotReadyException 记 debug 同时标记暂不可解析。54 的 isNonDocumentedAnnotation 分两路。解析到类时要求 `AnnotationUtil.isAnnotated(resolved,"java.lang.annotation.Documented",0)`。未解析时已知非文档注解判定只对 org.intellij.lang.annotations.Flow 全名成立。

通过筛选才在 64、69 取限定名加入 HashSet，键允许 null。新键直接通过，重复键在 78 再解析一次名称引用，83 仅在解析为 PsiClass 且带 java.lang.annotation.Repeatable 时接受。重复检查和后续链接查找没有复用构造器的异常处理。声明顺序决定同名非重复注解保留哪一项。

## 链接、属性与外观

* generateAnnotation 要求已有目标类、全名非 null，且 38 用该全名和上下文经 [JavaDocUtil.findReferenceTarget](javadoc-reference.md) 有结果，才在 63 创建 EMPTY 替换的类型。类型为空且没有索引异常且来自源码时包无效引用。推断和外部注解均不走此标红条件。
* 先写 @。除 JavaDocComplete 外 213 取短名，完整格式 225 取引用原文。类型可用且允许链接时，295 将链接放在名称上，目标是原解析类，仅完整格式用 plainLink。其他情况名称非 null 才直接着色。335 处理参数，361 给推断注解整体加斜体，387 仅 ToolTip 下给推断或外部注解加粗，413 最外层处理无效引用。
* 有属性才写括号，按原顺序以逗号和不换行空格分隔。命名属性用名称和带两侧普通空格的等号，缺值仍可保留名字和等号。数组值用花括号，数组项之间只有逗号。
* appendLinkOrText 对 PsiQualifiedReferenceElement 先在 11 取 canonical text，25 解析时捕获 Exception 并记 debug。解析到字段且需链接，将最后一个点改井号，没有点且有所属类则以所属类全名补前缀。201 以成员值为上下文再生成链接，标签为所属类简单名、点和字段名。禁用链接时使用相同短标签，缺所属类则用值的原文。其他值 282 取原文按语言高亮。

## 推断和外部注解的附加提示

需要链接、来自非源码、非 rendered 且非 ToolTip 才在 456 调 printAnnotationHint。内部模式的推断项额外加灰色斜体上标，默认 JavaBundle 资源为 i。69 获取 HelpManager，只有 HelpManagerImpl 才继续。推断和外部分别以 `inferred.annotations`、`external.annotations` 为帮助主题。单测直接用主题，普通路径 111 取帮助 URL。非空才在 126 建指向该地址的链接，内容是 DocumentationMarkup.EXTERNAL_LINK_ICON 的 icon 元素。

`HelpManagerImpl.getHelpTarget` 先按非空前缀试 webHelpProvider，再按顺序试 helpTargetProvider。此包找到 Docker、Qodana、Postman 三个 Web 前缀提供器，都不接上述两个主题。未找到后还判平台帮助，目标 Linux 不走 Mac 帮助。默认路径由 intellij.idea.customization.base.xml 覆盖的 IntelliJIdeaExternalResourceUrls 提供。BaseJetBrainsExternalProductResourceUrls 依区域与所选语言确定站点，接 help/idea、当前短版本与主题查询。活动键位可修改时取父键位，有效时由 KeymapHelpIdPresenterImpl 返回显示名。intellij.java.ide.resources.xml 绑定的 UtmIdeUrlTrackingParametersProvider 再按产品代码和短版本补参数。没有默认帮助供应器则没有链接。未假设实际区域或键位。

Rust 对照 `crates/java/src/navigation/java_doc/mod.rs` 的 write_at、format_annotation_args、format_annotation_value、inferred_ann，`declarations.rs` 的 AnnotationSite。Rust 先查源码或库样式，缺样式时按名字排除 Override、SuppressWarnings 和限定名 Flow。去重键找不到全名时退到注解名。IDEA 在解析失败时只显式排除 Flow，按可空的 getQualifiedName 判重。推断注解与其他来源的合并顺序、数组放置以及最终图标在 [Markdown 转换](symbol-markdown.md) 中的去留，应和 JavaDoc HTML 的中间结果分别核对。
