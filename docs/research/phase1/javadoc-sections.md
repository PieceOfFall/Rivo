# JavaDoc 标签、章节及顺序

IU-263.8311.190，接[方法正文继承](javadoc-inheritance.md)。REA 取 JavaDocInfoGenerator、PsiDocCommentImpl、PsiDocTagImpl、CharArrayUtil、CharArrayUtilKmp 和 JavaFeature。方法内数字为 JVM 偏移。JavaDocInfoHtmlPrinter 的 printParagraph 和 printLineBreak 分别只写 p 和 br 开标签，剩余结构见[打印器](javadoc-generation.md)。

## 先看 PSI 怎么提供内容

* `PsiDocCommentImpl.getDescriptionElements` 从第一个子节点起遍历，在首个 DOC_TAG 前停。排除注释开始、结束和行首星号，其他直接转 PSI，保留空白。`getTags` 只要直接 DOC_TAG。首节点类型为 DOC_COMMENT_LEADING_ASTERISKS 才令 isMarkdownComment 为真。
* `findTagByName` 若首节点属于 DOC_COMMENT_TOKENS 且其文本不含目标名称，直接失败。否则依次看 DOC_TAG，检查名称以 @ 开头，102 调三参数 CharArrayUtil.regionMatches。其委托 CharArrayUtilKmp 的 30 只要求从偏移 1 起还能容纳名称，115、123 逐字符比较，没有要求末尾相等。取**首个前缀匹配**。`findTagsByName` 在 29 取 getTags，66 对完整的 @ 加名称用 String.equals，取所有全等命中。
* PsiDocTagImpl.getValueElement 取首个 DOC_TAG_VALUE_ELEMENT、DOC_METHOD_OR_FIELD_REF 或 DOC_PARAMETER_REF。getDataElements 在这些之外还接受值 token、Java 引用、正文、行内标签、引用 holder、Markdown 引用和链接、片段引用、井号、方括号、圆括号、代码围栏、Markdown 代码块和逗号。getName 去首字符，无名称元素返回空串。
* `dataElementWithSpaces` 在 9 取数据，逐个加入。当前为非末项 DOC_COMMENT_DATA 且下一兄弟是 PsiWhiteSpace 时，若下一数据元素是仅空白的叶子则不补。其他在 116 加空白兄弟，再跳过一个兄弟，若后者之后还是 PsiWhiteSpace 则 162 再加。这和直接用 getDataElements 会有区别。

## 本地和继承的参数

方法按普通参数声明顺序生成第一组，方法类型形参声明顺序生成第二组。收集本地所有精确 param 标签，按值元素文本全等取首个。类型形参用带尖括号的名字，普通参数用名字。行名取当前声明，缺名用 CommonBundle 错误标题。类型形参加转义的尖括号，普通参数在 rendered 模式直接给名字。

`findDocTag` 在 2 取本地标签，命中则附上可继续查父声明的 provider。未命中且 rendered 时跳过，其他在 49 按[继承搜索](javadoc-inheritance.md)找。parameterLocator 和 typeParameterLocator 保存的是当前**序号**，到达父声明后先核对 owner 类型、序号范围和注释，再以父声明同位置的名称查 param。类型形参缺名时失败。没有说明的参数不产生行。

列表非空才开标题，各条之间加 br。generateOneParameter 在数据为空时给空串，否则用 code 包展示名。第一个数据元素中若含普通空格，从首个空格起也保留到说明里。剩余元素从索引 1 处理。嵌套 mapProvider 从父标签 getDataElements 去首项再递归转换后续 provider。生成的说明非空白才在名称后追加空格、短破折号实体、空格和说明。

## 返回值与异常

* ReturnTagLocator 优先单个 return 块标签。未找到且 JavaFeature.JAVADOC_INLINE_RETURN_TAG 可用（起点 JDK 16）时，遍历注释直接子节点，找第一个 PsiDocTag 且名称恰为 return。`generateReturnsSection` 本地未找到、非 rendered 且生成器元素为方法才在 88 另查继承。命中就开标题和段落，143 用补空白的数据，152 转换 provider 时不丢首项。这里未另判返回类型为 void。
* `getThrowsTags` 先全部 throws，再全部 exception，各自保持原序。generateThrowsSection 非 rendered 时在 20 再取方法声明的 throws 引用，任一组非空就开标题。每个注释标签先开段落，从补空白的第一个数据元素向下两层取 PsiJavaCodeReferenceElement。结构不符不补文字。可解析成类则 195 直接按类打印，其他 215 用原文本生成[引用](javadoc-reference.md)。228 按引用的 qualified name 记入集合，注释重复项不因此删除。
* 至少两个数据元素才追加短破折号。取直接子元素的首个 inheritDoc 值作为显式目标，299 对当前引用的限定名找父标签。exceptionLocator 对父标签同样先 throws 后 exception，接受全等或任一侧以点加另一侧结尾。328 从索引 1 写说明。此处提供器只给父标签去掉首项的原始数据，下一个 provider 为 null。
* 最后按 throws 声明顺序，372 用限定名作精确集合查询。未记录的引用新开段落，解析成功 422 按类，否则 440 按文本生成链接。没有从父方法无条件复制整张异常表的步骤。

## 其余章节

通用 generateCommonSection 先在有描述时写 content，再打开表、段落，依次 60 API、66 弃用、72 起始版本、78 另见。调用者负责追加其他行并闭表。方法在继承关系之后依次为弃用、普通参数、方法类型形参、返回、异常、起始版本、版本、作者、API、另见、未知。API 三项按 apiNote、implSpec、implNote 排。英文资源的后两项标题中间有 br。单个版本先于多作者。

* 单标签由 findTagByName 取得。31 取 children，40 跳过第一项，50 过滤行首星号，77 用空继承提供器输出。Markdown 弃用说明若 owner 是 PsiModifierListOwner 且 35 没有 java.lang.Deprecated 则省略。多标签用 findTagsByName，各自 70 取原数据，生成后 87 trim，再用逗号空格拼接，适用于 since 和 author。
* 另见取所有 see，每条 69 先补空白。getRefElement 跳过空白及空白的文档 token，仅检查首个剩余项。接受方法或字段引用、片段引用、DOC_REFERENCE_HOLDER，或首子为模块引用的标签值。除引用外有非空白项才有显式标签，按对象身份取引用之后的元素，未找到引用则从头收集，最后 trim。collectElementText 递归追加空白、Java token、非行首星号的文档 token，嵌套行内标签交 generateValue。
* 另见标签以小于号起就写到临时缓冲，以双引号起则 132 经 replaceUnicodeEscapeSequences 写主缓冲。其他 201 用引用文本或整条 tag 文本，显式标签决定 plain 标志，优先以生成器元素作上下文。每项单独按注释是否 Markdown 冲刷，随后非末项追加逗号和 br。
* 未知段按 getTags 顺序，跳过行内项，52 以精确集合排除上述已知名及 serial、serialField、serialData。其他每个标签以自身名称为标题，71 直接传该标签走单项渲染。一个有已知前缀的扩展名可能同时满足前缀查找和未知项条件。

Rust 对照 `crates/java/src/navigation/java_doc/comment.rs` 的 Comment::parse、`comment/inherit.rs` 的 Entry::part、`comment/sections.rs` 的 render、parameters、exceptions。Rust 按完整标签名 match，throws 与 exception 一次遍历按出现顺序放入同一数组，异常继承的末段近似匹配还要求至少一侧没有点。IDEA 的先分组再合并、限定后缀、单标签前缀和多标签精确匹配应分开对照。
