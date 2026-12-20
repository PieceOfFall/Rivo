# JavaDoc 外部正文的选择和改写

IU-263.8311.190，接[外部文档来源](javadoc-roots.md)与[目标的异步结果](symbol-entry.md)。REA 提取 JavaDocExternalFilter、AbstractExternalFilter 及嵌套类，核对 JavaDocumentationProvider、JavaDocumentationTarget、BrowserUtil 和 PlatformDocumentationUtil 调用点。本节只记录静态控制流。

## 候选循环和三种读取方式

`JavaDocumentationProvider.fetchExternalJavadoc` 复用一个过滤器，列表非 null 才遍历。44 调 getExternalDocInfoForElement，51 判字符串非空即在 59 返回，不 trim。ProcessCanceledException 跳到循环外，IndexNotReadyException 重抛，HTTP 状态异常记录 URL 和状态，其余 Exception 记日志，继续下一项。全部无结果返回 null。[符号文档](symbol-entry.md)调用者仍保留本地候选，首个 URL 与实际首个成功 URL 可能不同。

1. JavaDocExternalFilter 先记录当前元素。18 按有效内置端口和项目名构造前缀，docURL 匹配时按 IDEA URL 解析，100 截去项目路径查虚拟文件。命中用 UTF-8 InputStreamReader，142 调 doBuildFromStream，关闭 reader，179 调 correctDocText。结果为 null 才在 190 进入父类。空字符串也算已有结果，交外层决定是否继续。
2. `AbstractExternalFilter.getExternalDocInfo` 断言非界面线程，URL 为空或 14 读到静态 ourFree 为假就给 null。MyJavadocFetcher 构造时将标志置假，run 的 finally 恢复为真。检查和赋值在不同位置，没有在此形成原子获取。39 在线程池执行，44 等待时捕获 Exception 则给 null。正常返回后若 fetcher 保存异常，清除并抛出，否则 82 调 correctDocText。run 内部对 ProcessCanceledException 直接返回，IOException 才存入异常字段。不能把外层循环的处理套用到每个取消点。
3. fetcher 对 `jar:` 先 31 经 BrowserUtil.getDocURL 去锚点，按 VFS URL 查文件，用 VfsUtilCore.loadText 和 StringReader。其他经 BrowserUtil.getURL 取得 URL，89 至 102 调 HttpRequests.request、gzip(false)、connect。回调 6 取连接 contentEncoding，12 读取字节。没有编码时按 UTF-8 逐行找首个 parseContentEncoding 非 null 的值。156 用 MyReader 处理同一字节数组，有编码按名称建 reader，否则用 InputStreamReader 默认编码。MyReader 的两种构造都重置 ByteArrayInputStream。

## 起止条件和编码

`doBuildFromStream` 的入口令 searchForEncoding、matchStart 均真。正则忽略大小写，匹配按行 find。下列 force 控制未找到开始行时可否重读。

| URL | 开始 | 结束 | useDt / force |
|---|---|---|---|
| 以 package-summary.html 结尾 | `package\s+[^\s]+\s+description` | START OF BOTTOM NAVBAR | 真 / 假 |
| 含井号 | 空格、name 或 id、等号和双引号中的锚点，锚点先 escapeXmlEntities 再 Pattern.quote | 下一个带前置空格的 name 或 id 属性等号 | 假 / 真 |
| 其余 | START OF CLASS DATA | `SUMMARY ========` | 真 / 假 |

先写 HTML 开头、能转为 URL 时的 base 标签和继承列表样式。85 起至少读一行，逐行更新已识别的编码，在匹配开始行或文件结束时停。102 调用的 parseContentEncoding 先要求原行含小写 charset，再对 meta 用忽略大小写的正则，捕获由单词字符或连字符组成的编码名。最初按 UTF-8 扫描取首个，这里在找到起始行之前保留最后一次命中。

* 仅当输入为 MyReader，识别到的编码不等于 UTF-8（忽略大小写）且与 reader.getEncoding 不完全相等，181 清空并在 205 按新编码重读，关闭编码搜索，继续强制匹配开始行。
* 无起始行，221 清空。原先要求 matchStart、未设置 force 且是 MyReader 时才在 298 再读，这次同时关闭编码搜索和开始匹配。两次重读各自捕获 ProcessCanceledException 后结束。锚点缺失、直接内置读取及 StringReader 没有该宽松回退。

## 选中部分按什么顺序写出

* useDt 为假时 611 直接追加命中行及换行，进入公共尾段。为真时先写到下一行 trim 后忽略大小写等于 `<DL>` 或含 `<div class="description"` 为止，分隔行不加入。若先遇章节结束或 END OF CLASS DATA 标志，立即以 HTML 结束。319、329 的两个判断要求同一行既含 `</H2>` 又不含 H2，按这组条件无法触发跳过。
* 接着补 DL。447 开始第一轮，把行留在 classDetails。516 开始第二轮，直接写主缓冲，把字面 `<DT>` 换为 `<DT><BR>`。每轮遇大写化之后整行精确等于 HR 或 P 开标签停止。489、558 还会检查 FIELD SUMMARY、summary div、END OF CLASS DATA 和本节结束正则，触发时把 classDetails 补到主缓冲并结束。两轮正常结束也先写完第二轮再追加 classDetails 和 P 开标签。
* 616 公共尾段读到章节结束、类结束或 EOF。上述两轮和尾段均跳过含 HR 开标签或 class 为 blockList 的 ul、li 开标签的行。每次 appendLine 补一个 LF。674 判断以小写 `<li>` 和 LF 结尾时删五个字符，698 追加 HTML 结束标签。

## 引用和方法标题

correctDocText 先从 URL 去井号及其后文本，依次调 RefConvertor，再做[小于号修复](javadoc-links.md)。Java 只有一个转换器，忽略大小写、点匹配换行地选择 `<A.*?HREF="([^>"]*)"`。逐个保留原文间隔，在阻塞读操作内重写值，并恢复双引号。与内部正文的 HTML PSI 遍历分开。

* 1 用 BrowserUtil.isAbsoluteURL 查开头的协议样式，绝对地址原样返回。17 尝试[相对链接转 PSI](javadoc-links.md)，成功优先。未成功的井号开头接到去锚点后的完整 URL。
* 双斜杠继承原协议，要求能拆出主机和路径。单斜杠继承原协议及 authority，缺任一所需部分保留原 href。其余去掉 URL 最后的 htm 或 html 文件名，接 href，用 `/[^/^.]*/[.][.]/` 反复折叠至长度不再减小。
* 只有方法目标继续 213 在读操作内查所属类，构造全名及详细类型参数的展示文字。无所属类照旧。282 把 `<H[34].*>(.+?)</H[34]>` 的首次匹配换成包含类链接的 h3，模式忽略大小写并允许跨行，开标签部分有贪婪匹配。输出随即交文档目标，MCP 对 HTML 做 [Markdown 转换](symbol-markdown.md)。

Rivo 对照 `crates/classpath/src/sdk_docs/comment`、`sdk_docs/links.rs`、`crates/java/src/navigation/java_doc/comment/markup` 和 `crates/engine/src/tools/code/navigation.rs`。这些代码消费本地注释、链接与补充文档。未在该链找到同构的多 URL 过滤及外部 HTML 分段逻辑。URL 是否产生取决于配置，连接结果和实际请求走向不在本次代码结论内。
