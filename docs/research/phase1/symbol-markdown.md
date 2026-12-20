# get_symbol_info 从 HTML 到 Markdown

IU-263.8311.190。[文档异步结果](symbol-entry.md)中每份非空文档分别调用 `HtmlToMarkdownConverterKt.convertHtmlToMarkdown`，每次新建 `com.intellij.mcpserver.toolsets.util.HtmlToMarkdownConverter`。REA 所取该类的 SHA-256 为 `22548cabaa298d18567f53a85b98d7b49781463ff34674ca285f50d37b20ce8c`。`convert` 在 11、19 构造 StringReader、ParserDelegator，33 以 ignoreCharSet=true 解析，52 对最终整串做 Kotlin trim。外部按原次序以 LF 连接各结果，空字符串和空文档对象的处理不同。

## 文本和状态

Swing 先按 HTML 解析出回调。转换器没有直接按原文本中的尖括号切分。它维护单个输出缓冲、列表整数栈、保存空格的深度、引用块深度、行尾串、全局行和单元格计数、下次文字去缩进标志、一个 href 及结束标记栈。

* `handleText` 在保存空格深度小于等于零时，32、49 用默认标志的正则 `\s+` 换成一个普通空格。随后若需去缩进，61、67 对这一份文本做 `trimIndent` 并清标志，再追加。没有再对普通文本作通用 Markdown 转义。
* `lib/util-8.jar` 中 `StringsKt__IndentKt.trimIndent` 调空前缀 replaceIndent。16 分行，92、204、231 对非空白行取最小前导空白字符数。411 仅跳过首末位置的空白行，431 每行丢该数目的字符，519 用 LF 拼接。`StringsKt__StringsKt.trim` 从两端用 `CharsKt__CharJVMKt.isWhitespace`，接受 Character.isWhitespace 或 isSpaceChar。正则和最终裁剪的空白集合不能混同，例如不换行空格。
* 行尾串是 LF 后接每级引用一个 `> `。`addNewLine` 无条件追加。`addNewLineIfNeeded` 只在非空且没有以完整当前行尾串结尾时补一个。`addLineSeparator` 判断是否已经有连续两个，欠缺时也只补一个。`addSpaceIfNeeded` 只比较最后一个字符和普通空格，空缓冲不加。

## 回调分支

| 对象 | 开始或简单标签 | 结束 |
|---|---|---|
| h1 到 h6 | 对应数目的井号加空格，不在开头主动补行 | 必要时补行 |
| b、strong，i、em，s、strike | 分别追加双星、单下划线、双波浪线 | 再追加相同标记 |
| p、div | 298、305 仅列表栈空时按需补行 | 281 始终按需补行 |
| ul、ol | 330、355 分别压入 0 或 1 | 387 弹栈后 392 调 addLineSeparator |
| li | 有列表才 396 按需补行，每多一层缩进四个空格。448 出栈，0 写短横和空格，其他写当前序号、点和空格并递增，置去缩进标志，524 压回 | 409 按需补行 |
| pre | 保存空格深度加一，无围栏 | 减一 |
| code | 入栈前若已有保存空格深度，578 按需补行、写三个反引号、593 无条件换行，否则写一个反引号。之后深度加一 | 先减一，再按剩余深度在 476、491 做同类围栏或写单个反引号 |
| a | 641 取字符串 href，缺失用空串，写左方括号 | 写右方括号、括号中的 href，再清空该变量 |
| blockquote | 增加深度，719 重新计算行尾，723 无条件追加 | 减深度，349 重算，353、357 追加两次新行尾 |
| table | 清零行、列数，751 按需补行，755 再追加一行 | 522 按需补行 |
| tr | 行数加一，列数清零，793 按需补行 | 写竖线和换行，首行且列数正时按列数写 `\| --- `，再以竖线和换行收尾 |
| td、th | 列数加一，写竖线和空格，置去缩进 | 写空格，再置去缩进 |

`handleSimpleTag` 对 br 无条件换行。img 取字符串 src 和 alt，alt 缺失为空，只有 src 存在才写图片语法。input 的 type 忽略大小写匹配 checkbox，checked 按属性存在判定，207 补必要空格，写勾选或未勾选标记与空格，置下次去缩进。UnknownTag 的字符串等于 `latex_unknown_tag` 且存在 `latex_text` 时转字符串追加。没有 hr 分隔线输出分支。

每个开始标签做完自身处理后还读 869 的 COLOR 属性。字符串颜色存在则写带 color 的 span 起始标记。922 或 947 统一检查 CLASS，字符串中包含区分大小写的 `user-del` 即追加删除线标记，并登记对应结束值。颜色的 span 结束值排在删除线之后。967 把标签与结束值入栈。结束回调若栈非空先在 33 弹栈并追加非空结束值，没有对弹出标签做配对校验，再处理上表的普通结束逻辑。简单标签不走这个栈。

## Rust 对照

`crates/java/src/navigation/java_doc/comment/markup.rs` 分段处理 HTML 和内联标签。`markup/html.rs` 的 Tag 解析与 `markup/markdown.rs` 的 Markdown 合作，后者自己维护段落、空格、pre、引用、列表与多层表格。该 tag 分派里缺 src 以字符串 null 补齐图片，有独立相对链接解析，没有上述 COLOR、user-del、latex_unknown_tag 输出处理。表格状态用栈，IDEA 转换回调的行与列各只有一个字段。Rust 还有深度 64、输出 1 MiB 的约束。哪些事件实际到达需同时看生成器、内部文档过滤和 Swing 的容错解析，不能据孤立回调判定公开结果差异。
