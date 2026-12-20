# 类、变量、包与模块的文档正文

IU-263.8311.190 的 JavaDocInfoGenerator、JavaDocInfoHtmlPrinter、JavaDocColorUtil、ColorUtil。接[目标分派](javadoc-generation.md)，方法见[继承](javadoc-inheritance.md)，章节解码见[标签](javadoc-sections.md)。以下为快速文档分支，偏移以各方法的指令为准。

## 类与类型参数

* generateClassJavaDoc 对匿名类不写正文。其他类非 rendered 时开 definition 并开启签名标志。46 调 generateClassSignature，若该方法返回真则清标志并立即结束。正常清标志并关 definition。76、79 读导航注释并预处理。存在才按 93 通用章节、100 版本与作者、108 record 参数、114 类型形参、121 未知标签生成。缺注释只开空表。两者最终闭表。
* generateClassSignature 在 71 写注解，78 写修饰符。关键字选择依次是接口、枚举、record、普通类，注解类型在接口关键字前补 @。130 取引用文本，若为 null，142 将传入缓冲整个清空，返回真。162 用类本身作上下文求标签，189 写类型形参，再换行。
* 204 取 extends，枚举只过滤能解析到 java.lang.Enum 的项，未解析保留。277 取 implements。311 取 permits，捕获 UnsupportedOperationException 后给空数组。每个非空组写关键字、普通空格和类型列表再换行，364 去最后一个换行。generateRefList 在 45 按顺序生成类型。三项以内逗号后写不换行空格，四项起每个逗号后换行，用关键字长度加一的不换行空格缩进。类签名这里没有另写 record 的分量列表。
* record 的参数行按声明的 recordComponents 查本类注释精确 param 标签，有匹配才加入，不查方法的继承提供器。类的类型形参行按序号先查自身，再在非 rendered 情形调用 findInHierarchy，按 getSupers 数组查一遍，再按 getInterfaces 查一遍，命中首个。检查单个类时取该类导航注释，再按该序号的名字找标签。自动查找这一步没有跨多层递归，命中的提供器处理显式 inheritDoc 才从命中类继续，且忽略传入的目标参数。整个行生成只在本类有注释时被调用。
* **单独查看类型形参**时，33 的签名为带转义尖括号的名称、换行和可选 extends 列表。48 找 owner，要求是 PsiJavaDocumentedElement，73 取其导航注释。88 在全部块标签中按值 `<名称>` 查首项。137 至 166 跳过第一个子节点、行首星号和 DOC_PARAMETER_REF。183 用空 provider 输出，未自动查父类。

## 字段与局部变量

generateFieldJavaDoc 非 rendered 时 38 写字段签名，次序是注解、修饰符、字段自身类型、普通空格、字段名。去标签后的签名长度交 appendInitializer。61 对枚举常量在所属类 **getFields 数组**中查下标，命中则换行，用灰色包裹双斜杠、资源 enum.constant.ordinal 和下标。77、80 读导航注释。存在则依次通用章节、版本与作者、未知标签，缺失开空表。非 rendered 在 134 尝试颜色预览，最后闭表。

generateVariableDefinition 先写修饰符，可选在 43 写注解。47 取 originalElement，是变量则 71 取其类型，否则 80 取当前类型。生成类型、普通空格和按局部变量属性处理的当前名称，143 去 HTML 标签计宽，149 交初始化器。普通变量关闭注解开关，结束定义后只开表、尝试颜色预览、闭表。参数、record 分量和模式变量打开开关，分别处理说明。

`JavaDocColorUtil.appendColorPreview` 直接取当前初始化表达式，12、25 要求表达式类型的 canonical text 完全是 java.awt.Color。

1. new 表达式要求实参列表。131 对每个实参调常量求值，分别计数 Integer 与 Float。整数均裁到至少 0，多实参另截到 255。浮点通过大于 1 和小于 0 的判断裁剪。纯整数只支持一、三、四项，纯 Float 只支持三、四项，其他类型或混合组不输出。
2. 引用表达式 493、507 解析到字段且所属类全名为 java.awt.Color，才按原字段名反射读取 Color 静态值。非空才生成。
3. 475 或 585 追加 Preview 表格行，外层灰底 52×32，内层色块 50×30。ColorUtil.toHex(color) 使用 false，取 getRGB 低 24 位，以小写十六进制左补零至六位，不含 alpha。此处没有调用编辑器的 colorProvider 扩展。

## 参数、record 分量与解构

* 传入缓冲的 generateMethodParameterJavaDoc 先写定义。32 找最近方法或 lambda，必须是方法且参数直接父对象为该方法参数表。78 查 findTagInfoProvider，103 写 generateOneParameter 的整个名称和说明到 content。无参重载只返回说明，这两条结果不同。findTagInfoProvider 从常规 getDocComment 取全部本地标签，32 取参数序号，59 查本地名称或[按槽位继承](javadoc-sections.md)。
* record 分量要求直接父对象是 PsiRecordHeader，60 取本分量在头部数组的位置，84 按该位置查所属 record 的标签。模式变量从 pattern 进入，仅直接父对象为 PsiDeconstructionList 时查它在解构列表的位置，在 71、80 取解构类型并解析为类，106 复用相同步骤。
* getRecordComponentJavadocFromParameterTag 以当前类的分量数组为准，仅检查长度是否小于等于索引，负索引未在此显式拦截。31 直接取类注释，61 按声明分量名找 param。缺注释、缺标签、无数据给 null。129 按空 provider 渲染去掉参数名称后的说明，即使模式变量改名也以分量位置为准。

## 包、目录和模块

generatePackageJavaDoc 在 8、11 取 everythingScope 中的包目录，**每个目录内**先在 45 找 package-info.java。文件和 AST 都存在时，73 从 package 语句节点开始向前找 DOC_COMMENT_TOKENS，没有包语句就从末个子节点向前找，未强制注释紧邻语句。命中 96 走注释重载，只写通用章节和闭表。

同一目录没找到有效注释，110 试 package.html。存在即 127 处理并停止找其他目录。generatePackageHtmlJavaDoc 在 10 调 JDOMUtil.load，直接 body 子节点存在就用其 getValue，解析异常或无 body 保留原文。将注释结束符替换为两个数字实体，外包文档注释，79 由元素工厂解析。IncorrectOperationException 记 error 并退出，此时上层已走 HTML 分支。成功则写通用章节并闭表。

所有目录均未命中才 151 回退。generateDefaultPackageDoc 取包的类，空数组不输出。其余先 h3 标题，按简单名自然序排序，空名最后。仅当生成的**完整链接字符串**非空且首次出现时添加一项，依次选择枚举、record、注解、接口、抽象类或类图标，各项用 div 包裹。末尾仍调 printSectionsEnd。

generateModuleJavaDoc 在非 rendered 下写注解、固定 module 关键字和模块名。91、94 查导航注释并预处理，存在时 108 写通用章节并闭表。没有另加 open 或指令列表。

Rivo 对照 `crates/java/src/navigation/java_doc/mod.rs` 的 package_info 和 Doc::render、`declarations.rs` 的 explicit_permits、`comment/inherit.rs` 的 class_parameters。Rust 包入口限定当前包语句位置，按同包顶层类型简单名建 BTreeSet，并限制 4096 项。这和先逐目录找包注释、最后按链接去重存在静态差别。类型列表的三项阈值相同，父类划分、参数、注解、颜色预览和初始化器还需分别核对。
