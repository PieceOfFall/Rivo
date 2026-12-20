# JavaDoc 代码片段的输入、区域和展示

IU-263.8311.190。由 [generateValue](javadoc-inline.md) 的 868 进入 JavaDocInfoGenerator.generateSnippetValue。处理对象须为 PsiSnippetDocTagImpl，类型不对记 error。68 取值，缺失时在 80 取整个标签文本交 appendPlainText。89 取 body，98 取属性表。PsiSnippetAttributeListImpl.getAttribute 返回首个名称完全匹配的直接子属性。PsiSnippetAttributeValueImpl.getValueRange 对首尾单双引号独立去除，去完范围为空或反转则回到整个原文。

## 内嵌优先

1. 分别取 region 和 id，缺属性或值节点则为 null。有 body 时不查 class、file。208 以整个标签为 host 调 InjectedLanguageManager.getInjectedPsiFiles。返回非 null 则在 220 直接 List.getFirst 取 pair 的 first。没有取到元素才在 270 用原 body，没有额外判空列表。252、274、282 依次开块、生成正文、闭块。
2. 开块所用 getSnippetLanguage 取 lang 的值，按 Language.findLanguageByID 查找，缺失或查不到均用 JavaLanguage.INSTANCE。默认打印器用 PRE_CODE 类型，id 非 null 时把 XML 转义后的 id 放在 pre 上。
3. JavaPlugin.xml 在 multiHostInjector 注册 JavadocInjector，作用于 PsiSnippetDocTag，实际还要求 PsiSnippetDocTagImpl。其**注入语言**缺值对象、无 lang 属性、或 lang 值忽略大小写等于 java 时为 JShellLanguage。存在 lang 但缺属性值或无已注册匹配时用 PlainTextLanguage。其他交 LanguageUtil.findRegisteredLanguage，先精确 ID 再遍历比较不区分大小写的 ID 和显示名。这一步不能从开块所用语言反推。
4. getContentRanges 返回非空且不只是一个空范围时，85 启动注入，128 对每段加入 null 前后缀及同一 host，138 结束。能否真正取得注入结果还取决于平台注册、缓存和文件创建。

## 从标签切出注入范围

PsiSnippetDocTagImpl.isValidHost 恒真。getContentRanges 在 1 查是否为 Markdown 注释。无值、无 body、或 body 直接子节点中的 DOC_TAG_VALUE_COLON 数量不为 1 则返回空列表。取冒号末到正文末，111 左移为标签相对坐标。127 按 LF 用 String.split，结果数组长度为零时仍返回一个原范围。

* 20 和 26 找首尾非空行。空串视为空，普通注释也跳过只有空白及任意多个星号的行，Markdown 跳过空白围住三斜杠的行。首行下标可到数组长度，尾行最多退到 0。36 对两端之间求最小前缀，内部空行用整行长度。其他行按开头空白、**一个**星号或三个斜杠、随后空白计算，未命中取 0。没有候选时取 0。
* 44 从原起点累加跳过的行长和 LF。逐行 getIndentSize 先找本行注释前缀中的最后一个标记，普通模式扫描空格与星号，Markdown 依次扫描空格、斜杠、空格。标记位置不小于公共缩进则取该位置加一，否则取公共缩进。中间行包含 LF，最后一行不含 LF，最后一行起末均裁到原范围末尾。
* createLiteralTextEscaper 的 decode 对请求范围长度加一分配表并填 -1。只拼接完全被请求范围覆盖的段，逐 char 记录 host 内偏移。末端映射到请求范围的末尾。至少包含一段才返回真。超过表的偏移映射为 -1。isOneLine 为假。

## 外部片段

generateSnippetValue 在 197 跳到无正文分支，296 先查 class，只有属性不存在时 313 才查 file。两者都没有或属性没有值节点时不写内容。有值经 341 取引用、359 resolve，解析成 PsiFile 才开块。其余用 javadoc.snippet.not.found 及属性值调用 printUnresolvedLink。

* SnippetFileReference 在构造时从包含文件的 originalFile 找虚拟文件。缺失可用上下文所在文件。以其父目录的 snippet-files 子目录为根，class 按点分且补 java 扩展，file 按斜杠分且保留文件名。getDirectory 用 StringUtil.split 拆分，除末项外逐级 findChild。路径空、根或子目录缺失都失败。
* 末项取原属性文本最后一个分隔符之后到值范围末的内容。file 在 45 直接 findChild。class 在 80 尝试全名，缺失则 89 枚举子项，要求去扩展名后精确相同、扩展名与 java 忽略大小写相同。120 交所属文件的 PsiManager.findFile。这里没有普通 Java 类查找回退。
* SnippetMarkup.fromSnippet 在另一调用路径先尝试外部再取正文。当前 JavaDoc 入口直接选择元素并传入 fromElement，优先级不可互换。

## 正文分派

`generateSnippetBody` 在 19、27 取[片段标记](snippet-markup.md)及区域是否有活动操作。无活动操作时在 36 对区域中的 PlainText 取范围并集。没有范围则 65 写 javadoc.snippet.region.not.found。非 Java 文件或普通标签体在 103 直接取未加标记的内容。PsiJavaFile 在 93 以包含文件为树根遍历非空叶节点，要求叶范围与并集相交，且 SnippetMarkup.isTextPart 在叶的半开区间内找到至少一个文本位。输出整个叶。

* 标识符的父节点为 Java 代码引用且解析为 PsiMember 时，以所属文件对象是否相同区分外部目标。启用链接语义高亮，或启用代码块高亮且目标内部时，按类、方法、字段取样式。外部字段用字段样式，内部字段用局部变量样式。外部目标调用 generateLink，内部只写标签。
* 其他叶在代码块高亮开启时按关键字、字段或参数或类型形参的标识符、方括号、花括号、逗号、点、null、布尔、操作符取样式。方括号用 brackets，花括号用 parentheses。无样式时 XML 转义。存在活动操作则走 124 的 visitSnippet(region, true, visitor)，不再运行这套逐叶解析。

Rust 对照 `crates/java/src/navigation/java_doc/comment/markup/snippet.rs`、`snippet/java.rs` 和 `crates/syntax/src/javadoc/snippet.rs`。已有内嵌优先、class 优先、项目内 snippet-files 路径以及单独的 Java 链接生成。当前以内嵌语言文本或外部扩展名选 Java 分支，缺少正文和两种文件属性时显示原标签。需区分实际注入结果、缺值和无正文三种情况，保留现有读文件权限和大小预算。
