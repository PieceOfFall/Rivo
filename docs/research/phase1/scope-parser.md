# 作用域表达式从文本到集合

IU-263.8311.190。调用方是[作用域载入与引用](scope-names.md)。PackageSetFactoryImpl.compile 建 ScopesLexer，start(text) 后交内部 Parser.parse。ScopesLexer 是 FlexAdapter 加 _ScopesLexer。后者返回 BAD_CHARACTER、WHITE_SPACE、标识符、整数和各标点，ScopeTokenTypes 继承 TokenType。下列路径不在入口全局 trim 或跳过所有空白。

## 组合和引用

| 层级 | 读取 |
|---|---|
| parse | 先 parseUnion，结束时仍有 token 报错。错误位置取 tokenStart 加一。 |
| parseUnion | 至少一个 parseIntersection，遇两个竖线继续，按读入顺序构造 UnionPackageSet。 |
| parseIntersection | 至少一个 parseTerm，遇 `&&` 继续，构造 IntersectionPackageSet。 |
| parseTerm | `!` 递归读一个 term，左括号递归读 union 且要求右括号。以 `$` 起始的标识符整体交 NamedPackageSetReference，消费一个 token。其余进 parsePattern。 |

并、交的 create 对零项抛 IllegalArgumentException，单项直接返回原对象，多项构造时 CompoundPackageSet 拒绝任何 null 子项。匹配按原顺序短路，并遇 true 停、交遇 false 停。PackageSetBase 直接收 VirtualFile、project 和 holder，其他实现惰性通过 PsiManager.findFile 取 PsiFile，成功时同轮复用。非操作对相应调用结果取反。反向由 PackageSetBase.contains(PsiFile, holder) 进入时先取 VirtualFile，取不到为 false。取反、交、并的 getNodePriority 分别为 1、2、3，取反和交写文本时对子项数值更大的加括号，并和交缓存拼接文本。

## 模式与扩展

parsePattern 按 scopeParserExtension 列表依次调用 parseScope，首个非 null 确定 usedExtension。其后先 parseModulePattern，再在当前 token 为冒号时消费一次，最后只调已选扩展的 parsePackageSet。未识别或它返回 null 均报 Unknown scope type。没有解析失败后的二次选择。

模块模式无左方括号返回 null。有则逐个读到右方括号或输入结束，星号、点、连字符、波浪号、井号、冒号分别追加相应字符，标识符、整数、空白及其余 token 追加原文。循环后直接 advance，拒绝空串。此处没有像 parseParenthesized 那样显式检查闭括号。下面四个实现按各自识别条件列出，不能用表格行序替代扩展顺序。

* FilePackageSetParserExtension 只接受标识符 `file` 和 `ext` 且下一原始字符紧邻冒号或左方括号。消费标识符。用模块和文件模式构造 FilePatternPackageSet，两种前缀的 projectFiles 分别为 true、false。
* ProjectPathPackageSetParserExtension 要求 `projectPath` 紧邻冒号，拒绝非 null 模块。复用 parseFilePattern 后构造 ProjectPathPatternPackageSet。
* 上两种的 parseFilePattern 接受斜线、星号、点、连字符、波浪号、井号，空白 token 追加单个空格。标识符或整数保留原文，若前一个 token 为标识符则报错。整数不会设置 wasIdentifier。其余字符清该标志或在不可消费时结束，空模式报错。
* PatternPackageSetParserExtension 对非标识符直接给 ANY 的空 ID，不消费 token。标识符与枚举 ID 比较，src、test、lib、problem 在后紧邻冒号或左方括号时消费并返回枚举 ID，遇相同分隔符的未知非空名称返回 null。其他情况给 ANY 并保留原 token。parsePackageSet 用 Strings.areSameInstance 对照枚举 ID。parseAspectJPattern 只吃点、星号和标识符，拒绝连续标识符和空模式。
* DbPackageSetParserExtension 从当前原始位置检查 `ds[`，正则区域从 tokenStart 到 bufferEnd，lookingAt 要求一个或多个非右方括号字符或成对的右方括号，最后单个右方括号闭合。成功时重启词法器到匹配末尾，成对右括号反转义为单个。只在模块为空且已识别名称时构造 DataSourcePackageSet。

检查配置中的表达式需要按这条路径生成集合树，保留错误和未解析引用。`crates/inspect/src/profile.rs` 的直接属性读取尚未表达此层。文件和包匹配还受文件身份、索引和模块作用域制约。
