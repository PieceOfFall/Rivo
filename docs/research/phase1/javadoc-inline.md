# JavaDoc 正文的节点和行内标签

IU-263.8311.190。入口 JavaDocInfoGenerator.generateDescription 和[章节生成](javadoc-sections.md)最终进入四参数 generateValue。同名重载的指令偏移不可混用。下面的表按该方法内 JVM 调用位置标识。

## 节点、文本和递归

* isEmptyDescription 对 null 为真，其他逐项去掉普通空格、LF、CR、Tab 后仍有内容就为假。描述从 0 开始。ParamInfo 重载先取传入文本的首个普通空格及其后部分，存在时原样写出，再从元素 1 开始，提供器用 mapProvider 的去首元素模式。
* 起点有效时，用首个元素的偏移加文本长度作为预测位置，在 41 经 PsiUtil.isInMarkdownDocComment 找父 PsiDocComment 的 isMarkdownComment。每个元素开始偏移大于预测位置时，积累 HTML 代码的缓冲区追加一个空格。普通子缓冲区只在非空且末字符非空白时补一个。随后更新预测位置。
* 空白元素后紧跟行首星号 token 时，仅保留到最后一个 LF 并包含 LF，没有 LF 则保留原文。appendPlainText 调 StringUtil.replaceUnicodeEscapeSequences。连续反斜杠按奇偶判断，奇数且接一个或多个 u 和四位十六进制时替换成一个 char。剩余位数不足则保留前缀，无效字符处恢复普通扫描。此处与[字面量解码](constant-literals.md)的失败规则不同。
* `JavaDocInfoHtmlPrinter.flushSubBuffer` 在遇到可继承内容和 1304 结束时调用。普通模式直接追加，Markdown 模式对当前子缓冲区单独 String.stripIndent，再用 convertMarkdownToHtml 和空 server 参数转换。每次清空子缓冲区。继承内容递归进入自身的 generateValue，起始元素重新决定模式。

## 标签分派

| 调用点 | 标签 | 实际动作 |
|---|---|---|
| 710、745 | link、linkplain | 分别传 plainLink 假、真。引用由 getRefElement 选择。除引用本身外只要有非 blank 节点就有标签。取引用之后的节点或无引用时全部节点，collectElementText 后 trim。无引用时以 visitTag 为假收集整个标签。片段引用把上下文换成引用节点本身。另传是否缺少标签给 [generateLink](javadoc-links.md) |
| 722、857 | literal、summary | 都取内部节点，前者逐片 XML 转义，后者保留标记 |
| 733 | code、systemProperty | 同一生成方法，只有 code 可进入严格 pre 分支 |
| 789、809 | inheritDoc | provider 及 getInheritDoc(tag.getValueElement()) 都存在才先输出当前部分再递归，沿用返回的下一提供器。未找到不写占位。见[继承次序](javadoc-inheritance.md) |
| 818 | docRoot | 当前类、成员的所属类、或其他目标的父类节点。按类全名中点号个数重复上级目录并去末尾斜杠。没有类、无全名、无点都为空。嵌套类名的点也参与 |
| 835 | value | [取字段、求值、格式和链接](javadoc-initializers.md) |
| 845 | index | 先找 PsiDocTagValue 后代并原样写其文本。没有时跳过空白和行首星号，找第一个含双引号元素。首尾引号不同则取之间部分，仅一个时从其后继续，后续非空白非星号元素各补一个空格，到首个引号停止。无引号时不写 |
| 868 | snippet | 看 PsiSnippetDocTagImpl 和片段属性、正文、外部引用及区域 |
| 881 | return | 写 `Returns `，在数据元素中仅丢前导 PsiWhiteSpace，保留 provider 递归生成，再固定追加句点 |
| 891 | 其他 | 按子节点顺序仅排除 DOC_INLINE_TAG_START、DOC_INLINE_TAG_END 和 DOC_COMMENT_LEADING_ASTERISKS，其余以 appendPlainText 处理，未单独删除标签名 |

Markdown 代码节点在 949 用 getLanguage 打印行内内容，985 用 getCodeLanguage 打印块。两者取 getCodeText。1014 的引用链接取 getLinkElement 文本和 PsiMarkdownReferenceLabel.getLabelText，解除左右方括号前的反斜杠。当前元素缺失时用第一个子节点作上下文，plain 标志为非短链接。一般 PsiMarkdownLink 则经 collectElementText。

## literal 和 pre

`generateLiteralValue` 取从索引 2 到末节点之前的子节点，跳过行首星号。若索引 2 恰为以空格开头的 PsiWhiteSpace，只去一个普通空格。其他空白处理同样截到最后 LF。可选 XML 转义后经 appendPlainText。若 SDK 缺失或至少 1.8，并且非严格 isInPre 通过，就保留前导空白。其余 trimLeading。

JavaDocUtil.isInHtmlTag 只看非行首星号的 PsiDocToken。向前逐兄弟小写后取最后一个 `pre>`，位置大于零才查看前一字符。为斜杠则失败，为左尖括号时宽松模式即成功，严格模式要求 trim 后以该串结束，142 跳往 184。未找到有效位置且严格模式遇非空文本会失败。**向前扫描自然结束也落到 184**。严格模式接着向后寻找第一个有效关闭，要求首个 `pre>` 前为斜杠且 trim 后以 `</pre>` 开头，否则非空 token 即失败。不能把这段逻辑改写成通用 HTML 栈。

`generateCodeValue` 先按不转义的 literal 规则取内容。严格 code 块倒查已有缓冲区末尾非空白位置，53 截短，60 区分大小写去末尾 `<pre>`，85 交 printCodeBlock。倒查的 charAt 没有空缓冲区保护。其后的普通节点若紧邻该行内标签且未处于下述块内，1112、1118 先去前导空白再去开头 `</pre>`。其他 code 和 systemProperty 在 104 删除全部 LF，107 trim，131 交 printInlineCode。

## 一对 HTML 标记可以跨节点

1. 当前没有积累代码时，先在整个节点找 `<blockquote><pre>`，找不到才找 `<pre><code>`，区分大小写。开头之前走普通文本。两种结束串各自成对。appendHtmlCodeBlockContents 的 50 在当前输入中找完整结束串，找不到则 227 追加并继续。
2. 积累过程中遇 code 标签，231 按不转义的 literal 提取，若首字符为普通空格则略去一个，对 XML 转义后的文本追加并继续。遇其他行内标签则写出原开始串和积累的普通内容，清状态后正常分派。文件结束仍未闭合也只写开始串和内容。
3. 找到结束串时只取**当前输入到结束串前**的部分。65 追加，224 返回 null。调用者没有继续处理同一节点中结束串后的尾部。blockquote 形式且内容含左尖括号时原样保留两端，内容经 appendPlainText。其余情况在 152 打开对应类型代码块，176 先处理 Unicode，再 179 用 Strings.replace 一次解码小于、大于、与号、数字 39 和双引号五种实体，188、197 分别将 `&nbsp;` 和 `&#64;` 换成普通空格和 @。204 强制以 Java 语言调用 printHighlightedText，217 关闭。

Rust 对照 `crates/java/src/navigation/java_doc/comment/markup.rs` 的 html、generate、index_label 和 `inherit.rs`。html 已有丢弃结束标记后同一数据段尾部的分支。当前按字符串段 split_once，不能直接认定与跨 PSI 节点的临时缓冲区相等。docRoot 用包名段数，和 IDEA 的类全名点数在默认包与嵌套类场景有静态差异。
