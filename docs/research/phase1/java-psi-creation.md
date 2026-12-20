# 从文件视图到 Java 源文件

版本 IU-263.8311.190。接[文件视图](file-views.md)。本页以同版平台、Java PSI 与 syntax 归档中的方法体、JVM 指令和插件描述符为依据。数字指方法内的字节码偏移，另标明的大小为字节。四个工具取得文件后都要区分真实的 Java PSI、纯文本、二进制和无文件四种情况。文件对象的创建和首次读取语法树可以分开。

## 选择语言和根

1. `FileManagerImpl.createFileViewProvider` 在 69 调 `LanguageUtil.getLanguageForPsi`。轻量虚拟文件上显式指定的语言优先。否则从给定文件类型或文件自身的 `LanguageFileType` 取语言。没有语言则返回空。先看注册在 `Language.ANY` 的替换器，取第一个有效的具体语言，再调 `LanguageSubstitutors.substituteLanguage`，按当前语言找具体替换。返回 ANY 会报错，没有匹配则保留语言。
2. 此构建的 `lang.substitutor` 描述符中未发现显式的 JAVA 专用替换。全局的 `ScratchFileServiceImpl.Substitutor` 顺序为 first。若是轻量文件，用原件定位 scratch 根，再把传入文件交给该根的 `substituteLanguage`。split 前端还有 `FrontendLanguageSubstitutor`，先确保监听服务初始化，查询 holder，仅在取得 ThinClientLanguage 时尝试按扩展顺序取首个非空默认语言，否则保留所取的语言。注册不等于本地后端加载。
3. `processLanguageSubstitution` 跳过 `VirtualFileWindow`，按项目独立的键在文件上记替换语言 ID。发生替换变化时还检查 CAS、此前是否已有替换以及单元测试条件，符合时才申请重新解析。工厂可按语言或文件类型接管。普通 `SingleRootFileViewProvider.calcBaseLanguage` 先处理二进制为 ANY、超限文本为 PlainText，再用替换后的语言，缺省为 PlainText。
4. `AbstractFileViewProvider.getPsi` 对非真实文件，在管理器和本视图都还没有缓存时先登记视图。`SingleRootFileViewProvider.getPsiInner` 在 11 排除非基础语言。缓存未命中时 29 创建，失败需检查读权限并在 40 用 `NULL_PSI_FILE` 占位，50 CAS 发布。竞争失败且本次创建了真实文件时取胜出值，检查是否同一对象，并令弃用的 `PsiFileEx` 失效。若本次只持有空哨兵则不走该读回路径。132 把哨兵转回 null。无参 `createFile` 重新抛出控制流异常，其他异常记错后返回空。
5. `AbstractFileViewProvider.shouldCreatePsi` 排除非轻量且被忽略的文件。还有无锁路径。真实本地文件要有父目录，找不到目录 PSI 时可对库源码、类文件例外放行。`createFile` 对非二进制、非 SPECIAL 且未超智能分析限制的文件才从 `LanguageParserDefinitions.INSTANCE.forLanguage` 取定义并调 `createFile(provider)`。未取得语言 PSI 的文本按大小分 `PsiLargeTextFileImpl` 和 `PsiPlainTextFileImpl`。二进制与 SPECIAL 走大或普通二进制 PSI。CLASS 有专用工厂和创建覆盖。

## 两种限制

| 判断 | 条件和短路 | 本构建缺省 |
|---|---|---|
| `SingleRootFileViewProvider.isTooLargeForIntelligence` | 10 检查可复制的 `OUR_NO_SIZE_LIMIT_KEY` 和原件豁免。轻量文件显式 YES 直接超限。44 读扩展名对应上限，55 用传入大小或读文件比较，严格大于才超限 | `idea.max.intellisense.filesize` 为 2500 KiB，即 2,560,000 |
| `isTooLargeForContentLoading` | 用内容加载上限，无上述智能分析豁免。`fileSizeIsGreaterThan` 对轻量非二进制先用字符数，小于阈值一半直接放行，超过阈值直接拒绝，边界区间才在 64 取文件字节长度。其他文件直接比较字节数 | `idea.max.content.load.filesize` 为 20 MiB，即 20,971,520 |

`FileUtilRt.parseKilobyteProperty` 解析整数字符串，换算到字节，负值给整型最大值，超范围饱和，格式错误用默认值。加载阈值还取 20 MiB 和两项配置的最大值，`PersistentFSConstants` 的分析阈值用配置和加载阈值的较小者，测试环境可另设。`FileSizeLimit.Companion.getValue` 用空串代表无后缀，对后缀配置和系统默认值取较大者。重复后缀告警后建映射，扩展变化清缓存。`fileEditor.fileSizeChecker` 两个声明为 JS 与 TypeScript 系列，均不含 java。

## 语言级别如何进入语法树

* `PsiUtil.getLanguageLevel(element)` 对目录调 `JavaDirectoryService`。非物理文件先尝试用导航目标文件。Java 文件取自身级别，其他文件若有上下文则验证后递归，无效上下文抛错，无上下文才使用解析服务的虚拟文件级别或 HIGHEST。
* `PsiJavaFileBaseImpl` 按文件用 `LANGUAGE_LEVEL_KEY` 惰性缓存。`getLanguageLevelInner` 先在 17 取 Java 原件级别，再查强制设置的 `PsiUtil.FILE_LANGUAGE_LEVEL_KEY`，随后才检查脚本。97 找现有树的首叶，叶不存在或以 `#!` 开头才在 128 读视图首行。首行也要有 `#!`，186 分参数，193 用第一个 `--source`，其位置须大于 0 且有后继，238 经 `LanguageLevel.parse` 转为 SDK 能支持的最高级别。无效或异常回退。对本地文件，finally 比较原始参数与已存值，发生变化时保存并排队重新解析，正常返回和异常出口都有对应指令。
* 517 调 `JavaPsiImplementationHelperImpl.getEffectiveLanguageLevel`。空文件或默认工程在 20 取工程级别。其他情况 34 取已推送级别，`JavaLanguageLevelPusher.getPushedLanguageLevel` 优先父目录，再取文件。未命中时 66 找模块，80 要求属于源码，90 取模块自定义级别或工程级别。再往后才在 104 区分轻量文件用 HIGHEST，125 尝试从类根取级别，144 退回工程值。
* `getClassesLanguageLevel` 要求源码根为目录并能定位相对目录。取包含该文件的库的 COMPILED 根，再取 SDK 的 CLASSES 根，按虚拟根去重。284 对每个对应目录调 `getPsiFileInRoot`，先在 15 找同名 class，未获 Java PSI 时在 51 遍历子项找首个有效的 Java 类文件 PSI。296 取该文件的语言级别。所有根均无结果时 312 取工程扩展值。无法取得相对路径会记错并返回空。
* `JavaLanguageLevelPusher` 接受源码中的目录，文件必须等于源码根。模块值来自 `LanguageLevelUtil`，工程和文件的即时值来自自定义扩展的首个非空结果，当前描述符未见该扩展注册。属性变更时只对直属非目录 Java 族子文件发 `filePropertiesChanged` 和 `levelChanged`。`LanguageLevelProjectExtensionImpl` 保存的枚举名未知或无显式值时用 `JavaRelease.getHighest`，其 registry 键 `java.highest.language.level` 在 `intellij.java.psi.xml` 默认 27，找不到标准版本会抛错。另一个常量 `LanguageLevel.HIGHEST` 固定为 JDK_27，修改 registry 不会修改该常量。

## 建树和索引时的分流

`intellij.java.psi.impl.xml` 的 JAVA 对应 `JavaParserDefinition`。它创建 `PsiJavaFileImpl`，由 `JavaStubElementTypePsiElementMappingRegistry` 映射节点，缺失映射时抛 `IllegalArgumentException`。它的 `createParser` 明确抛 `UnsupportedOperationException`。`createLexer(project)` 使用工程级别或 HIGHEST，返回适配器，和下面基于具体文件的调用位置分开。

1. `getFileNodeType` 返回 JAVA_FILE，`JavaFileElementType` 的 stub 版本是 71，`createNode` 建 `JavaFileElement`。`parseContents` 在 9 调 `com.intellij.lang.java.parser.JavaParserUtil.createSyntaxBuilder`，14 和 19 取 PSI、语法两个 builder，34 取随 builder 返回的语言级别，37 调 `doParse`。
2. 上述 `createSyntaxBuilder` 在 60 读 `IndexingDataKeys.FILE_TEXT_CONTENT_KEY`。71 若节点折叠就取节点字符，否则优先索引内容，缺失才回到节点字符。108 取 `PsiUtil.getLanguageLevel(psi)`。只有 PSI 为文件且索引内容存在，才在 137 调 `obtainTokens`，148 取 token 列表词法器，其他情况 160 直接建 `com.intellij.java.syntax.lexer.JavaLexer(level)`。文本选择和 token 缓存条件分别判断。
3. `obtainTokens` 以该 PsiFile 为缓存依赖，输入为视图内容、按文件级别构造的词法器与取消回调。若节点语言不属于 Java 族则调整为 Java，205 向 `PsiSyntaxBuilderFactory.createBuilder` 传节点、词法器、语言、文本和额外转换器。
4. `doParse` 在 17 标记开始，28 构造 `com.intellij.java.syntax.parser.JavaParser(level)`，31 和 35 调 `getFileParser().parse(builder)`，42 闭合 JAVA_FILE。外层 41 和 46 取构成树的首个子节点，65 记解析诊断。

## Rivo 对应与剩余问题

`76d1a4b` 的 `crates/core/src/project.rs` 源文件上限为 16 MiB，`crates/syntax/src/parse.rs::syntax_tree` 用 UTF-8 字节数再次检查，超限返回错误。`crates/java/src/index/words.rs` 的词索引另用 4 MiB。`crates/project/src/idea/mod.rs` 会读工程和模块级别，但 `parse_once` 按语言选 tree-sitter 语法，未接收上述逐文件级别。源码、库附带源码、复制件、临时内容和索引内容的选择仍要各自核对。文件解析器内部的错误节点、延迟方法体、类文件 PSI 及其源码映射另行追踪。本页没有运行样本或改动解析实现。
