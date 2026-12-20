# JavaDoc 的签名与类型文字

IU-263.8311.190，JavaDocInfoGenerator、PsiFormatUtil、VisibilityUtil 和 JavaPsiBundle。这里讨论[文档正文](javadoc-generation.md)中的定义。外部 HTML 锚点有[另一套格式化规则](javadoc-links.md)。数字是方法内指令偏移。

## 修饰符与声明顺序

generateModifiers 在 4 以选项 16384 调 PsiFormatUtil.formatModifiers。依次如下，无修饰列表则为空。各词之间用普通空格。VisibilityUtil.toPresentableText 调 JavaPsiBundle.visibilityPresentation，将 packageLocal 显示为 package-private。修饰符不为空时，方法后方分隔用打印器的不换行空格，类和变量用普通空格。返回值只计修饰符字符串长度。

| 顺序 | 条件 |
|---|---|
| public、protected、private、packageLocal | public 和 packageLocal 要显式，protected、private 看属性。声明语句里的局部类若命中 packageLocal 分支使用本地化的局部类前缀 |
| static、abstract | 要显式。枚举类跳过 static，接口本身跳过 abstract |
| sealed、non-sealed、final | 都要求显式。枚举类跳过 final |
| native、synchronized、strictfp | 本调用选项 16384 排除这三者 |
| transient、volatile | 取属性，transient 额外要求变量 |

`generateMethodSignature` 在 Javadoc 位置按以下顺序写入。

1. 35 逐行写注解，47 写修饰符，55 写类型形参。非空类型形参后加不换行空格。89 取原始元素，仍为方法就 113 取它的返回类型，否则 122 用当前返回类型。有返回类型才在 143 写类型和不换行空格。161 取当前名，接左括号。
2. 210 按当前形参列表遍历。229 求缩进。非空列表先输出 br。每项开头用普通空格重复缩进次，294 写同行注解，301、309 将原始元素转为参数后取类型，320 写类型，再写不换行空格和 355 的当前名称。两项之间用逗号和 LF。非空列表末尾再写 br，然后右括号。
3. throws 从方法的 throwsList 取 referencedTypes。有内容则先 LF、关键字、不换行空格，再按数组顺序 537 取 canonical text，543 作为引用交 [generateLink](javadoc-reference.md)。之间是逗号和不换行空格。ToolTip 路径省略方法修饰符与参数名、无首尾 br、缩进为零，并对异常取 presentable text。

`getIndent` 在非 ToolTip、文件存在且不是 PsiCompiledFile 时 20 读 CodeStyle.getIndentSize(file)，其余非 ToolTip 返回 4。CodeStyle 经 getSettings(file).getIndentOptionsByFile(file) 取 INDENT_SIZE，项目设置、文件覆盖和推断时机都影响结果。

## 类型形参

generateTypeParameters 先按当前 owner.hasTypeParameters 判空。12 取 originalElement，另一个 PsiTypeParameterListOwner 时切换到该对象读列表，88 的包含文件仍用原调用者。114 检查每个形参的 extends 引用是否非空，117 用 iand 和数量大于一合并，两项都计算。132 以这个条件的**取反**作为 getIndent 的首参，独立于 useShortNames。只有缩进大于零才在起始尖括号后和每项后输出 LF。

每项先写缩进，191 生成类型注解，接形参名，缺名用 CommonBundle 错误标题。234 读引用类型，非空加带两侧空格的 extends，288 以原始 owner 为上下文递归生成界，用带两侧空格的 & 连接。不同形参之间用逗号和普通空格，亦即换行前仍有该空格。尖括号经打印器转义。

## 输出一个类型

`generateType(buffer,type,context,generateLink,useShortNames)` 返回长度，前两个简化重载默认生成链接且不用短名。类型注解在独立缓冲中渲染，113、116 去标签与 XML 转义后按 Java 字符串长度加一。声明位置和数组维度的处理分开。

* 数组 25 先递归最深分量，再以当前最外层数组为起点逐维向内，61 在每一维前生成可带前置空格的类型注解。通常写 `[]` 计二。只有最初输入为 PsiEllipsisType 且循环到最后一维才写三个点计三。
* 非数组 144 先写类型注解。基本类型取 canonical text 再转义，长度取原文。捕获的通配符先还原为其 wildcard。写问号，有界才加带左右空格的 extends 或 super，296 递归生成界。
* 类类型 331 调 resolveGenerics 取类和替换器。IndexNotReadyException 仅记 debug。无类时 378 看索引状态，dumb 取转义类名，其他 413 取转义 canonical text 包为无效引用。无全名或属于类型形参时按 useShortNames 取 presentable 或 canonical text 并转义。
* 有全名且非类型形参，短名模式从内向外遍历所属类，把非空名称依次放在前面，遇到 null 停止。其他用全名。需要链接时 547 再以这个名字和原上下文生成链接，否则按类声明属性直接写名称。
* 587 类有形参则另开参数缓冲。606 按类的声明顺序，664 逐个 [substitute](type-substitution.md)，结果非空在 694 递归输出，逗号空格计二。任何一次替换为空都使整个参数缓冲不追加，之前累加的长度以及两个尖括号的长度仍计入返回值。不能从返回长度断定实际输出了参数。
* 并集与交集在无链接时直接转义 presentable 或 canonical text。有链接时分别取 getDisjunctions 或 getConjuncts，958 逐项递归。长度初始为类型注解长度，每次仅在累计长度大于零时先加三字符分隔符，分别为带空格的竖线或 &。其他未识别类型给零。

Rust 对照 `crates/java/src/navigation/java_doc/mod.rs` 的 Doc::render、`declarations.rs` 的 modifiers、format_type_params、source_type、`types.rs` 的 ty 和 `indent.rs`。Rust 由符号 flags、显式父类型和源码节点拼接，参数换行直接写 LF。IDEA 的 br 与 LF 先进入 HTML 再由 [Swing 转换](symbol-markdown.md)。Rust 多类型参数取 first_bound，IDEA 先取原始 PSI 再看 extends 列表的引用数。替换不全、声明身份、隐式修饰符和缩进来源需分开对照。
