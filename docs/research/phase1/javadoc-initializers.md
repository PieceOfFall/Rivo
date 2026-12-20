# 签名里的初始化器与行内值

IU-263.8311.190。入口为 [JavaDoc 声明](javadoc-declarations.md)中的 generateFieldSignature 和 generateVariableDefinition。以下偏移均为 JavaDocInfoGenerator 相应方法内的 JVM 指令位置。标签检查的调用者与渲染分开判断。

## 宽度、换行与截取

* 两个签名都在写出名称后将局部 signatureBuffer 交给 StringUtil.removeHtmlTags，再取 String.length。该重载对空文本返回空串，否则用 MyHtml2Text(false) 和 ParserDelegator 解析。handleText 追加可见文本，开始和简单标签遇 breaksFlow 且已有内容时追加平台行分隔。此处不启用跳过 style 的标记。IOException 记错误后取已有文本。长度和后续 substring 都以 UTF-16 代码单元计。
* `appendInitializer` 先取当前变量 getInitializer。存在时 20 用 String.trim。34 比较签名长度加完整的 trim 后文本长度，严格小于 80 才接一个空格。达到或超过则换 LF，64 用所在文件的 [CodeStyle.getIndentSize](file-code-style.md)，83 逐次 printEscapableChar 写空格。没有把等号和空格的宽度加入判断。
* 109 打印带操作符样式的等号及一个空格。115 的 newLineIndex 取 CR、LF 首次下标的较小值，未出现的一项取长度。有换行时 140、143 仅转义首行并追加三个 ASCII 点。无换行时 165 将**原 PSI** 交 MyVisitor，后面两种情况都执行 169 的计算值判断。
* 无 initializer 时仅枚举常量有分支。226 取参数列表，235 调 canComputeArguments。无列表为假，存在列表则逐项通过 JavaPsiFacade 的常量服务求值，任一为空即假。空列表通过。245 交 MyVisitor 打印原参数列表，和枚举序号生成彼此独立。

## 原表达式怎样再生成

`generateExpressionText` 对传入元素调用 accept。MyVisitor 的普通表达式和引用使用该表达式的 Project、Language、getText 和签名高亮配置，交 printer.printHighlightedText。参数列表生成左右括号，依次访问子表达式，用逗号和空格分隔。方法调用的 methodExpression 取原文经 escapeIfNeeded，用方法调用样式，参数列表单独访问。

new 表达式先写带空格的关键字。数组按最内层元素类型生成，再由外向内逐维打印类型注解、方括号和该维存在的表达式，最后访问数组初始化器。其他已知类型调用 generateType 后 acceptChildren。类型为空时只有先前已写的关键字。

## 追加计算值

`calcInitializerExpression` 要求有初始化式、非空修饰符列表并具有 final 属性，且初始化式既非 PsiLiteralExpression 也非 PsiPrefixExpression。63 用[常量求值](constant-evaluation.md)的语言分派入口，传的是当前初始化表达式。为空即不追加。

1. 75 取结果 toString，按**变量类型**处理。java.lang.String 在 103 调 shortenPathWithEllipsis，超过 120 时留前 33、三个点及末 84，再到 106 escapeStringCharacters，外加双引号。StringUtil 处理退格、Tab、换行、换页、回车、反斜杠、双引号，按 isPrintableUnicode 将不可打印的 char 写成大写四位 Unicode 转义。char 直接加单引号，其他沿用结果文本。
2. 140 后取元素工厂，以变量作上下文重新解析文本。IncorrectOperationException 记 info 并返回 null。无结果时保留已写原表达式。
3. appendInitializer 的 184、194、202 用灰色样式包住 appendExpressionValue。该方法先写两侧有空格的等号，trim 后取首行，用新表达式的工程、语言和高亮配置打印，若截断再附三个点。

## 行内 `{@value}`

`generateValueValue` 在 7 的 getRefText 取得引用原文并 trim。getRefElement 仅跳过 PsiWhiteSpace 和空白 PsiDocToken。第一个其余元素必须是 PsiDocMethodOrFieldRef、PsiDocFragmentRef、DOC_REFERENCE_HOLDER，或首子节点为模块引用的 PsiDocTagValue。第一个不合格就停止。collectElementText 在递归中取空白、Java token 和非行首星号的文档 token，遇可处理的行内标签则转到 generateValue。16 在标签节点下另找 PsiDocFormatString。

* 引用文本为空仅在当前文档元素为字段时取它。非空而没有井号就补前导井号。93 以当前元素为上下文走[引用查找](javadoc-reference.md)，捕获索引未就绪并记 debug。只保留字段结果。
* 136 直接取该字段的初始化式。147 的 dumb 状态给空值，否则 160 直接调用 JavaConstantExpressionEvaluator，关闭溢出异常。此处没有检查该字段是否是 static 或 final。表达式内部出现的变量仍走各自的常量限制。
* 存在格式串则 184 调用 String.format，传入单个值，包括上一步得到的 null。该方法没有本地捕获格式异常。无格式且结果为字符串时加双引号。非空结果于 222 做 XML 转义。233 用字段 equals 当前元素判断，当前字段直接写文本，其他字段在 261 用 printLink。无字段或最后仍为空时 272 追加原元素全文。
* `ValueDocTagInfo.checkTagValue` 在标签有首子节点而语言级别低于 Java 5 时给版本错误。若引用存在且能解析，依次要求字段、static、有初始化式且对其直接求值非空，失败分别给相应消息。未解析不在此处报这三类错误。该类本身 getReference 返回 null，检查读取的是传入值节点的 getReference。

Rust 对照 `crates/java/src/navigation/java_doc/expressions.rs` 的 initializer 和 `mod.rs` 的调用。当前取 variable_declarator 的 value，超过 4096 字节或包含 LF 就整段省略，对对象创建特殊处理类型，调用者直接拼接等号和文本。`comment/links/value.rs` 已区分当前字段和嵌套引用，另有格式子集、二进制字面量路径和求值预算。上述差异只是代码路径对照。
