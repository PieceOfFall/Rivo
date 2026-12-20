# JavaDoc 的链接、锚点和正文清理

IU-263.8311.190，接[文档入口](javadoc-generation.md)。REA 定位 JavaDocInfoGenerator、JavaDocInfoHtmlPrinter、JavaDocUtil、JavaDocumentationProvider、PsiFormatUtil、DocumentationManagerUtil 和 PlatformDocumentationUtil。以下位置按目标方法内 JVM 字节偏移。这里只追生成与改写，最后的超链接由 [Swing 回调](symbol-markdown.md)处理。

## 先写链接

* `JavaDocInfoGenerator.generateLink` 的五参数版本令 shouldHighlightLabel 等于 plainLink 取反。六参数版本 43 调 `JavaDocUtil.findReferenceTarget(manager,refText,context,false)`，IndexNotReadyException 仅记 debug，目标仍为 null。显式标签保留，缺标签再于 87 调 getLabelText。109 输出链接，115、118 按原标签去 HTML 后的 Java String 长度计宽，和实际追加的字符数分开。
* `appendMaybeUnresolvedLink` 在目标为空时 16 查 DumbService。索引期直接追加标签，否则 41 打印无效引用 span，颜色来自全局 WRONG_REFERENCES_ATTRIBUTES，缺色回退 red。目标存在且允许高亮，满足签名生成中开启签名高亮，或开启语义链接高亮之一时，91 调 tryHighlightLinkLabel。110 交给打印器。直接以 PsiElement 调 printLink 时先写 URI 到临时缓冲，空串无输出。字符串重载经 DocumentationManagerUtil 写 `psi_element://` 链接，非 plainLink 在标签外加 code。
* 高亮时类用类声明属性，包用类名属性，方法和字段用各自声明属性。成员按首个左括号前的最后一个点拆开，类名、点、成员名分别着色，括号起的余文交语言高亮。其他元素用目标语言 lexer。tuneAttributesForLink 在签名生成中或颜色已有区别时保留原属性，普通文本色或标识符色可克隆后改为 DOC_COMMENT_LINK，单测取 HYPERLINK_ATTRIBUTES。无 EditorColorsManager 时保留输入。

`JavaDocUtil.getReferenceText` 决定 URI 主体。包给全名，类优先全名再简单名。字段给所属类引用再接 `#字段名`，方法给所属类引用、井号、方法名和带圆括号的形参列表。两者无所属类都保留井号。方法 233、249 各读一次文件代码样式的逗号前后空格，281、284 对每个类型取[擦除](method-signatures.md)后的 canonical text。方法参数在 376 查声明范围，若为方法则递归取方法引用再接井号和 423 的参数索引。其他参数不落入普通命名元素分支。模块名后加斜杠，其他命名元素取名称，未覆盖给 null。

## 再扫描完整 HTML

1. `JavaDocInfoHtmlPrinter.sanitizeHtml` 对空全文给 null。上下文非空且全文按 Locale.ROOT 大写后含 `HREF="` 才进入 HTML PSI 解析。47 至 67 按 html 扩展取得文件类型，以当前毫秒和 false 构造 `DUMMY__.html`。门槛针对整篇，单独一个单引号链接不能触发。触发后按 PsiTreeUtil.findChildrenOfType 结果逐个处理 XmlTag，115 要求 ROOT 小写名为 a，143 取 href，160 取值元素。缺失则跳过。
2. 177 至 194 用值文本范围取得起止，保留上一段结尾到值开始的原串，215 切原文作为 href。228 调 createReferenceForRelativeLink，正常给 null 则留原文。若遇 IndexNotReadyException，243 记 debug，264 将当前已写前缀最后六字符替换成 `wrong-href="`，再追加仍为空串的临时引用。lastRef 移到旧值的结束位置。循环结束只在 lastRef 大于零时追加原后缀并切到新串。
3. 无论上下文是否可用，349 忽略大小写把 `<p/>` 改为 `<p></p>`，360 将所有 `/>` 改为 `>`。postProcess 再调 PlatformDocumentationUtil.fixupText，对 `<(?=[^/!\p{Alpha}])` 匹配的小于号做实体转义。末尾孤立小于号不满足前瞻。

## 值如何解析

`JavaDocInfoGenerator.getElementForRelativeLink` 在 23 按第一个井号拆分，区分没有片段和空片段。路径为空时当前字段、方法在 71 上升到所属类，其余用上下文本身。非空路径按以下顺序处理。

1. 88、97 忽略大小写要求 .htm 或 .html，去最后扩展名。118 对包取全名，对其他元素要求所属文件为 PsiClassOwner 并取包名。失败给 null。
2. 133 处理每个开头的 `../`，每次去包的最后一段。空包再退失败。169 将斜杠换为点，接到剩余包后。短名等于 package-summary 时 226 按前缀找包，否则 242 按上下文 resolveScope 查类。目标为空给 null。
3. 只有目标为类且片段存在时找成员。含连字符或左括号则 289 遍历 getMethods，321 用 `getHtmlMethodSignatures(method,null)` 精确匹配。其余 360 遍历 getFields 按完整片段比名称。二者都取首个，成功将目标换为成员并清空片段。这里不调用 getAllMethods 或 getAllFields。未命中保留原类和片段。
4. createReferenceForRelativeLink 将 `psi_element://` 与 getReferenceText 串接，片段仍非 null 时加 `###` 及片段。查不到类与查到类但查不到成员走不同回退。

## 片段候选的顺序和类型

`JavaDocumentationProvider.getHtmlMethodSignatures` 建 LinkedHashSet。24 可先按传入的首选语言级别生成，38、52、66 再按 10、8、5 生成。链接扫描传 null，外部 URL 传方法的语言级别。formatMethodSignature 在 90 调 PsiFormatUtil.formatMethod，替换器 EMPTY，显示形参、通常显示方法名，最多 999 项，用逗号空格分隔，超过追加逗号空格及三个点。

* 参数选项 139266 取类型、全名、擦除非类型参数的顶层类型。PsiFormatUtil.formatType 11 先替换，46 判断能否解析为类型参数，命中则保留。其他类型 61 取擦除，若输入是可变参数且得到数组则 84、87 重建省略号类型。级别至少 15 时额外置 65536，28 直接擦除，跳过上述特殊处理。空类型写字面 null，其余 129 取不带注解的 canonical text。formatTypeSafe 重抛取消，根因为失效 PSI 时补父元素类别包装 RuntimeException，其他异常继续抛。
* 至少 10 的构造器省去方法名，101 在最前加 `<init>`。至少 10 的全部签名 126 去掉普通空格。8 至 9 在 152 将左右括号和逗号空格改为连字符，161 将每个 `[]` 改为 `:A`。更早维持原格式。

Rivo 对照 `crates/java/src/navigation/java_doc/comment/links/relative.rs` 的 relative_reference、relative_owner、anchor、matches_signature，`comment.rs` 的 method_target 和 `crates/java/src/documentation.rs` 的 DocMethod::target。Rust 在 href 为空时直接返回，空路径按当前类型或所属类型处理。三种片段均由同一个已形成的目标引用改写，源码列表固定逗号空格。IDEA 在命中成员之前独立计算用于匹配的签名，命中之后另取引用文本。类型形参、可变参数和逗号设置都是可定位的静态差别，未做行为验证。
