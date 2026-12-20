# Swing 如何补齐或忽略标签

沿用[同版 JBR 模块与 DTD](swing-html.md)。`javax.swing.text.html.parser.Parser` 默认 strict=false。`TagElement` 保存 DTD 元素、HTML.getTag 得到的标签或 UnknownTag，另有 fictional 标志。MCP 只收到解析事件，插入的标签也能触发[转换器](symbol-markdown.md)的普通开始与结束回调。

## 起始标签

`parseTag` 在 1239 读折小写的标识符，无名字且紧邻右尖括号时可复用 recent。image 改 img。DTD 不认识的元素报告后以 unknown 和原名称继续。1350 解析属性，斜杠会设置 net 标志，不直接把非空标签当成成对闭合。非空元素开始后跳过紧邻的一组 LF、CR 或 CRLF。已知元素在 1590 调 `legalTagContext`，若 skipTag 置位就清位退出。1616 发开始或简单标签。非空元素类型 1、16 在 1658、1666 走 literal，其他在 1684 给栈顶设置 net。正文解析遇斜杠且栈顶 net 会执行一次显式结束。

### legalElementContext 的实际顺序

1. 空栈且不是 html，在 31 插入隐含 html，再试当前元素。否则 47 先尝试栈顶 advance，成功记首次 html、head、body 状态并返回。因此后面的忽略条件仅在无法直接接纳时起作用。
2. 父 table 子 td 或 th，以及父 tr 子不是 tr 时置 insertTag。其余在父子名字对象不同或元素为 body 时，195 可进入 `ignoreElement`。重复的 html、head、body，没有 dl 祖先的 dt、dd，table 下除 PCDATA 和 input 之外的某些不合法项、列表直接下的 font、已有栈时的 meta、已见 body 后的 style 会触发忽略。忽略设置 skipTag，返回调用者处理。
3. 父 table 且当前不为 tr、td、th、caption，若先前未忽略则 306、312 插入 tr 并重新尝试当前项。否则在非 insertTag 情形且栈顶可结束时，试各祖先能否 advance。383 成功就 400 连续隐式结束到该层。祖先不能结束则停止向上找，能结束但不允许省略结束标签时有提前返回假分支。
4. 472 尝试内容模型的确定首项。若有且并非 head 遇到 PCDATA 的例外，532、538 递归准备并插入该首项，需要时报告缺开始标签，再试当前项。否则 600 展开模型中可选元素，按顺序筛掉 excluded 及带必需属性的元素，713 取内容模型能以当前项开始的第一个，在 731、737 插入后重试。
5. 仍不行，765 若栈顶可结束且不是 body，则 834 结束后重试，否则返回假。`legalTagContext` 失败时遇断流标签压在不断流标签上，49 关闭当前层再试。若存在 head 则 94、102 一直关到包含 head 再试。最后报告 unexpected，没有统一的丢弃行为。

## 内容模型

`TagStack` 继承父层的包含、排除位图，当前元素有新增时克隆并合并。`advance` 先按传入元素的 index 排除，再试当前 ContentModelState 并在有后继时更新它。没有状态且当前类型为 19 可直接通过，否则看包含集。`excluded(int)` 是另一条调用，在 12、15 取本栈元素的 index，未读入参作为位下标。`terminate` 无状态直接真，否则调用对应状态。

`ContentModelState.advance` 与 `terminate` 在 7 均有六个操作符分支。不可把下表等同于按标签名匹配。

| 模型 | 接受元素 | 能否结束 |
|---|---|---|
| & | 按顺序找首个未使用且 first(token) 成立的子项，用 long 位图标记。其余必需项都满足时可向 next 传递 | 未使用项全可空且 next 可结束 |
| 星号 | 当前可接收则进子模型并回到自己，否则试 next | 只看 next |
| 加号 | 进子模型并增加次数，已有至少一次才能切换 next | 次数为正或模型可空，再看 next |
| 逗号序列 | 按当前位置取子项，若可开始或可空，进入该项并保存下一位置或后继 | 从当前位置往后没有必需项且 next 可结束 |
| 问号 | 能开始则进子模型，不能时试 next | 只看 next |
| 竖线选择 | 选择第一个能以 token 开始的分支 | 至少一项可空且 next 可结束 |

叶子按对象身份匹配，成功交给后继，没有后继而目标有模型时为该模型建状态。`ContentModel.first(token)` 对选择及 & 按元素下标缓存判定。序列遇首个不可空且不能接收的子项即失败。无参数 first 对 &、星号、问号、选择返回空，序列和加号继续取首项。没有 next 时，判断后继可结束视为真。

`html32.bdtd` 的 table 模型允许重复 tr 或 caption，tr 可重复 td、th、script、map，td 和 th 可容纳正文块。li 接受嵌套列表，p 不能直接容纳另一个 p。省略开始标签的位出现在 html、head、body、tbody。允许省略结束的非空项包括上述四个以及 p、plaintext、frameset、tr、td、th、dt、dd、li、option、thead、tfoot。空标签包括 img、br、input、hr 和 unknown。这里要结合恢复算法判断，没有把每个 tbody 当作必加节点。

## 结束与错误

* 简写结束可取 recent。空栈或无匹配项报告并退出。结束前若缓冲以 LF 结尾，854 检查 pre，在 pre 中仅长度大于一且倒数第二个字符不是 LF 时去掉一个，其他普通状态直接去掉一个。未知结束标签另有预处理，再在 922 刷文本，935 加 ENDTAG=true，944 发简单标签，未弹出普通栈帧。
* 栈顶 table 只接受 table 结束。栈顶 tr 或 td 只接受自身或 table。普通匹配先关闭中间元素，再显式关目标。非栈顶 font 有忽略分支，center 只跨过可省略结束的元素。`endTag` 先刷新文本，按省略和模型是否可结束报告问题，仍回调并恢复外层 recent。
* 注释开始前单独冲出已积累的文本。`parseComment` 非严格分支还识别带感叹号的结束形式。`handleEOFInComment` 若有 LF，先把首段给注释回调，余下部分换成新的 CharArrayReader 并重置暂存。否则报 eof.comment。DOCTYPE 由 parseMarkupDeclarations 转到 parseDTDMarkup 读过。literal 对文本规范化换行并解实体，读到匹配结束名或文件末尾关闭。errorContext 直接结束到 body，空栈再补 body。

Rivo 对照 `crates/java/src/navigation/java_doc/comment/markup/markdown.rs` 的 `html_in`、`tag`、`finish` 和 `markup/html.rs`。当前按片段切出尖括号、单独处理注释、维护段落列表表格等状态。首行分隔符、单元格尾空格和列表缩进都依赖收到的事件序列。确认输出还需结合上游生成器是否产生了这些结构。
