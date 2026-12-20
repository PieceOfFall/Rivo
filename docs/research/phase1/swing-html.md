# 文档转换之前的 Swing HTML 解析

IU-263.8311.190 自带 JBR-25.0.5.1+1-635.102-nomod。[MCP 转换器](symbol-markdown.md)的入口用 REA 从同版工具 JAR 定位。这里的被调用类位于 jimage，使用 JDK 的 jimage 从该构建的 `jbr/lib/modules` 取 `java.desktop/javax/swing/text/html/parser` 及 HTML、HTMLEditorKit 相关类，使用同版 Fernflower 与 javap 核对。模块镜像 SHA-256 为 `4296ca28adfba56c926b8ef49402ebf95830c5d04266824e7e93091dd3f1bc0f`，`html32.bdtd` 为 `dd4ee1825d02792f49f5b016e52d0742779e4f8b9e16fb69ab3dff1f3556d58a`。

## 从文档到回调

`ParserDelegator.getDefaultDTD` 同步按 AppContext 缓存 html32。首次从 DTD.getDTD 取得对象，按同包资源读取 bdtd，成功注册。取默认 DTD 的 IO 错误与读取资源的异常有输出诊断的路径。每个 parse 新建 DocumentParser，传入 reader、callback 和 ignoreCharSet。MCP 传真，所以 meta 不触发这里的编码切换。

`Parser.parse` 初始化行计数、头部状态及缓冲，`parseContent` 在当前线程未中断时循环。遇中断恢复中断标志后退出。正常读完依次 `endTag(true)` 再关闭输入。IOException 进入 errorContext、报告后重新抛出，其他 Exception 报告并打印异常。finally 对剩余栈帧直接调用 handleEndTag 并清缓冲。正常回到 DocumentParser 时通知主要行尾类型，MCP 转换器的输出行尾仍由自己的 LF 和引用深度决定。

* `DocumentParser.handleStartTag` 更新 body、head、title、style、script 深度。恢复插入的标签用只有 IMPLIED=true 的新属性集，真实标签使用解析出的属性后清空。`handleEmptyTag` 只在正文内或 meta、base、isindex、style、link 时发简单标签回调。结束时减对应计数，title 还设置 seentitle。
* `handleText` 在 20 将 script 文本交给注释回调。其余仅在 body、style 或尚未结束的首次 title 中在 61 输出。Parser 的脚本专用路径还会读到脚本末尾，trim 后剥外部注释包裹，再发注释并关标签。MCP 转换器没有把普通注释、脚本注释和错误回调写入正文。

## 先折叠空白，再交转换器

`TagStack` 继承父层 pre 标志，`HTML.Tag.isPreformatted` 只对 PRE 和 TEXTAREA 开启。普通 code 仍经过解析器的空白折叠，转换器自己的保存空格计数在后面生效。

* `parseContent` 把 CR 或 CRLF 按一个 LF 处理，分别计数。在 pre 状态保留制表、普通空格和换行。其余将连续的这些字符作为待写的一个普通空格，ignoreSpace 时抑制。普通文本或实体开始一段文本前检查 PCDATA 所在位置，若前一标签 breaksFlow 就清掉待写空格。写入普通字符或实体后清抑制。实体解析后的字符直接拷入缓冲，不再当标签或实体入口解释。
* `startTag` 对空标签、无前项或前项断流且当前文本长度零的组合直接清待写空格。其他在 38 调 `handleText(TagElement)`。后者 1 遇断流标签清空格并在非 strict 时开启抑制。有实际文本，或有待写空格且栈非空、前项不断流并在 66 接受 PCDATA，才构造文本回调。允许时把待写空格加在尾部，非空标签可令后续空白暂时抑制。234 的 title 路径也会转入文本处理。
* 同版 `HTML.Tag` 设置 breaksFlow 的标签为 blockquote、body、br、center、dd、dir、div、dl、dt、form、h1 至 h6、head、hr、html、isindex、li、menu、noframes、ol、p、pre、td、th、title、ul。table 和 tr 不在其中。元素的 block 属性另存。

## DTD 和实体

按 `DTD.read` 逐项读取本地二进制并验证文件末尾。版本 1，名字池 491 项，507 条实体记录对应 255 个不同名称，同名值一致，88 个元素条目。`defineEntity` 保留最早同名定义。与 `crates/java/src/navigation/java_doc/comment/markup/entities.rs` 的 HTML4 常量逐名及码位核对，252 个标准名称相同。另有 #RE、#RS、#SPACE，分别对应 CR、LF、普通空格。lang、rang 沿用 U+2329、U+232A。

1. `Parser.parseIdentifier` 首位限 ASCII 字母，随后可含 ASCII 字母数字、连字符、点、下划线。标签和普通属性名折小写，实体名保留大小写。`parseEntityReference` 在 & 后不是 # 又无法读名字时只返回 &，保留剩余输入。# 后既非数字也非 x 或 X 时，尝试读取带 # 前缀的名字，失败报告并返回原前缀。
2. 十进制和十六进制都用 JVM int 累积。识别 x 后即使没有数字也会以当前累积值走数字路径。363 调 `mapNumericReference`。小于 65535 时 130 至 159 按内置 30 项映射，其余转 char。达到 65535 走 Character.toChars，非法范围返回空数组。
3. 名字和数字后可消费一个分号或一组 LF、CR、CRLF，其他字符留待继续读。名字在 582 先原样查，默认 strict=false，失败在 604、607 用无参数 toLowerCase 再查。只有 general 实体才交付值。未知名字保留 & 和名称，仅原来有分号才补分号。已经消费的换行不放回。

## 属性

`parseAttributeSpecificationList` 普通路径将属性名转小写。带等号的值由 DTD 类型决定是否把 ASCII 字母折小写，201 处类型 1、11、7 或无定义时保持。无等号先按枚举值反查属性，再按名字取声明和默认值，仍无值时可能得到 `#DEFAULT`。非严格模式另能跳过逗号、接受双引号包裹的属性名或处理首个无名字的等号。缺失声明、重复和非法枚举值会报告错误，仍可能在 770 经 HTML.getAttributeKey 后，在 787 或 801 用原名字或已知键加入属性集。

`parseAttributeValue` 接受单双引号，无引号时空白、尖括号或 EOF 终止。默认非严格模式在 408 处理实体，按同一个大小写标志追加。`startTag` 检查必需属性时只报告缺失，随后 151 或 180 继续发回调。DTD 的 img.src 是必需项且没有默认值，整个属性缺失时不会在此处自动补字符串。未知标签和上下文恢复另看标签栈。

Rust 的 `markup/html.rs` 逐片段扫描带引号标签，`entities.rs` 对命名项只收 ASCII 字母数字、长度最多八，退到 ASCII 小写，数字用 u32 和 Rust char。尾部只剥分号或 LF。命名值表相同无法证明换行、溢出、代理项、非标准名称、未知名或分段输入处理一致。
