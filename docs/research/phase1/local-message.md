# 从检查描述模板到 MCP 文本

IU-263.8311.190，入口为 `LocalInspectionsPass.createHighlightsForDescriptor` 的内层重载。这里的四种文字来源要分开，依次是描述模板、渲染后的描述、用于高亮的普通消息和可选的富文本提示。MCP 从 HighlightInfo 读 description。模板准备和重定向见[问题创建](local-descriptor.md)。

## 渲染顺序

`ProblemDescriptorUtil.renderDescriptor(descriptor,element,0)` 在调用方 107 传入 flags 0。描述模板、提示模板和两份渲染结果分别经 NotNullLazyValue.volatileLazy 读取。模板为 null 时转空串，非 ProblemDescriptor 的提示用描述模板。两个模板字符串相等时提示复用已渲染的描述。114 先取描述，独立提示只有需要展示时才取。

1. `renderDescriptionMessage` 开头的位 1 分支在这条链关闭。不会在仅含 `#loc` 而没有 `#ref` 时按 getLineNumber 加一插入本地化行号。
2. 94 调 unescapeTags。`XmlStringUtil.isWrappedInHtml` 检查开头和结尾恰好是 `<html>` 与 `</html>`，两头都忽略大小写，不预先 trim。没有完整包裹时，把小写 `<code>` 和 `</code>` 都换成单引号。
3. 含 `<xml-code>` 时进入专门的分割路径。`StringUtil.split` 先按开标签分割，丢掉分隔符和空项。各段若含闭标签，就再按 `</xml-code>` 分割，第三参数 false 保留分隔符在前一 token 末尾。重组时带闭标签的 token 删除闭标签并保留实体原貌，其余 token 才解实体。没有开标签时，只有未被完整 HTML 包裹的消息走解实体。`Strings.unescapeXmlEntities` 的表只包含 `&lt;`、`&gt;`、`&amp;`、`&#39;` 和 `&quot;`。
4. 101 调 removeLocReference，依次全量删除 `#loc `、` #loc`、`#loc`。位 4 关闭，不在这里去 HTML、换行转空格或在首个正下标 `#treeend` 处截断。
5. 如包含 `#ref`，171 提取一次引用文字并替换所有该标记。193、204 再删除 `#end` 和 `#treeend`，211 用 Java String.trim。这个次序也作用于刚插入的引用内容。

## 引用文字

`extractHighlightedText(CommonProblemDescriptor,...)` 只给 ProblemDescriptorBase 及其子类取当前绝对范围，其余用 null。这份范围与传入渲染的 PSI 锚点范围分开。

* 元素缺失或无效、无 containingFile、该文件 view provider 的 document 为空，均返回空串。先在 50 读不可变文档字符序列。元素有范围时 93 按文档的原始元素区间截取，没有范围才用元素 getText。
* 两个范围都有时，给高亮范围平移负的元素起点。相对起点非负且元素序列长度**严格大于**高亮范围长度才在 155 用子串。否则保留整个元素。这里没有独立的相对终点钳制。区间切片失败不能直接解释为空串。
* 167 先 `StringUtil.first(ref,100,true)`，按 UTF-16 code unit 取前 100，超长时加三个普通英文句点。179 再 collapseWhiteSpace。skipWhitespaceOrNewLineForward 处理普通空格、制表符和 LF，移除两头、内部统一为一个空格。不能先压缩再计长，不能用 UTF-8 字节数截断。

## 高亮消息和 tooltip 分流

`LocalInspectionsPass` 在判断工具启用之后才生成 plainMessage。只看渲染结果能否以**区分大小写的小写** `<html>` 开头，不要求对应的尾标签。命中时 XmlStringUtil.stripHtml 依次去开头的 html、body 和末尾的 /html、/body 包裹，再按 `<[^>]*>` 全部删标签，解五种 XML 实体，最后将 `&nbsp;` 或 `&#32;` 换成普通空格。这一步没有再次 trim。未命中时原样保留渲染结果。因此同一个大写 HTML 包裹可以通过前面的完整性判断却不走这里的纯文本转换。

256 检查 showTooltip，266 才取提示，284 调 `DaemonTooltipsUtil.getWrappedTooltip` 并交给弱 interner。以小写 html 开头的消息先 stripHtml，其余按 escapeString 转义。是否附加说明看当前工具静态描述，空字符串拒绝，null 允许。说明链接用 `#inspection/` 加本次问题短名，包含本地化文案、Darcula 配色分支和活动 keymap 中 ShowErrorDescription 快捷键。缺快捷键管理器时为空。包装结果另存为 escaped tooltip。

[高亮创建](local-highlight.md)分别接收 plainMessage 与提示。`lintSupport.createLintProblem` 在 84 读 description，null 时变空串。对照 `crates/inspect/src/lib.rs` 各规则的文字来源及 `crates/engine/src/tools/code/inspection.rs` 的输出，先判断模板和锚点是否相同，再检查引用、实体、两次 HTML 判断。此处没有推出具体检查器选用的资源键、语言包或参数值。
