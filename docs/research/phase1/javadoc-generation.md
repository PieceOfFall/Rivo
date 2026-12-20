# 从 Java 文档目标到生成器和打印器

IU-263.8311.190。[符号文档目标](symbol-entry.md)的常规路径给 `JavaDocumentationProvider.generateExternalJavadoc` 传入元素与可空 URL 表。该方法在 16 调工厂。内部重载在 11 先 `generateDocInfo`，14 再 `JavaDocExternalFilter.filterInternalDocInfo`，后者在本构建原样返回。这里还没有尝试远端响应。候选方法列表及外部请求的选择另有分支。

## 工厂传入什么

`JavaPlugin.xml` 的应用服务为 `JavaDocInfoGeneratorFactory`。`createImpl` 在 14 取 JavaDocHighlightingManagerImpl，17 传 rendered=false，18 至 31 顺序取签名、代码块、行内代码模式、链接语义高亮、提示饱和度，34 创建生成器。该重载配 JavaDocInfoHtmlPrinter，最终构造器检查行内模式非空，但没有将这个入参存为实例字段。不要从另一个双参数构造器或可配置 builder 的默认值推断此入口。

`DocumentationSettings` 经 `ClientDocumentationSettings.getCurrentInstance` 取当前客户端服务。以下为发行包声明和代码，实际设置仍允许被用户覆盖。

| 设置 | local | remote |
|---|---|---|
| 快速文档签名 | Registry 的 `documentation.component.enable.highlighting.of.quick.doc.signatures`，出厂 true | false |
| 代码块 | AdvancedSettings 的 `documentation.components.enable.code.blocks.highlighting`，出厂 true | false |
| 链接语义高亮 | `documentation.components.enable.highlighting.of.links`，出厂 false | false |
| 代码背景 | `documentation.components.enable.code.background`，出厂 true | true |
| 行内代码 | `documentation.components.enable.inline.code.highlighting`，出厂 AS_DEFAULT_CODE | AS_DEFAULT_CODE |

本地服务在 `intellij.platform.analysis.xml` 绑定 LocalDocumentationSettings，单元测试模式时前四项为真且行内使用 SEMANTIC_HIGHLIGHTING。远程服务在 `intellij.platform.backend.split.xml` 绑定 GuestDocumentationSettings。AdvancedSettings 声明来自 `intellij.platform.ide.impl.xml`，Registry 默认值在 `lib/util-8.jar` 的 `misc/registry.properties`。`getHighlightingSaturation(false)` 读 `documentation.component.highlighting.saturation.for.hints`，默认 100，单元测试模式使用 100。裁到 0 至 100 再乘 0.01。另一路 rendered.docs 默认 65。

生成器构造还调用 `JavadocGeneratorRunProfile.getSdk` → `PathUtilEx.getAnyJdk`。若项目 SDK 属于 JavaSdkType 即采用。否则收集各模块非空的 JavaSdkType，按 `JavaVersion.tryParse(sdk.getVersionString())` 比较，未知排前，取最大值。无候选给 null。`JavaSdkImpl.getJavaVersion` 按版本串 computeIfAbsent，`JavaSdkVersion.fromJavaVersion` 按 feature 映射枚举，下标超过现有条目给 null。代码标签在 pre 中的处理会区分 SDK 缺失或至少 JDK 8 与较旧版本。

## generateDocInfo 的顺序

1. 10 调 `generatePrologue`。仅当导航元素、包含文件、虚拟文件和转换后的 URL 都可用，打印器才写含 base href 的 HTML 头及 body 开始标记。
2. 18 调 `generateContainerInfo`。包直接打印包全名并标为代码。类只看 Java 文件的非空包名，105 能查到包才在 168 生成包链接，查不到当代码打印。其他成员排除无所属类、数组伪类和无全名类，294 给类全名追加不带详细界的类型形参文本，309 生成所属类链接。打印器用 bottom 容器，包和类用包图标，成员用类图标，接不换行空格和链接或代码。其他目标没有独立的容器。
3. 35 调 `generateDocInfoCore(buffer,false)`，以下按指令顺序选择首个符合的类型。返回假则整个方法给 null，即使缓冲已有头部也不保留。
4. URL 参数非 null 时，若缓冲非空且 55 判定有源码，仅留 debug 诊断。其他情况添加居中提示，包含检查过的 URL 数、按原序的 URL 及 `open://Project Settings` 链接。`elementHasSourceCode` 对目录先映射包，对包取 everythingScope 下所有目录，其他元素取导航文件。任一虚拟文件满足 ProjectFileIndex.isInSource 即真。缺包、缺导航或缺文件给假。
5. 200 由打印器 `postProcess` 调 sanitizeHtml，结果非 null 再 `PlatformDocumentationUtil.fixupText`。普通 JavaDoc 定义放在 definition 的 pre，正文放在 content，章节放在 sections 表。每个标题开始 tr、首 td 与 p，分隔时结束首格开第二格，`printSectionEnd` 只写结束 td。隐式结束 p 和 tr 依赖 [Swing 恢复](swing-recovery.md)。

| `generateDocInfoCore` 位置 | 目标和动作 |
|---|---|
| 26、58 | 类型形参优先于类，分别调类型形参与类生成器 |
| 90 | 方法含构造器 |
| 122、154 | 模式变量、方法参数 |
| 186、218、250 | 字段、record 分量、其余变量 |
| 282、299 | 目录经 JavaDirectoryService 取包，失败返回假 |
| 331、372、389 | 包直接进入，包语句先由 JavaPsiFacade 用全名查包，失败返回假 |
| 419 | Java 模块。到此仍无对应类型则返回假 |

Rivo 对照 `crates/java/src/navigation/java_doc/mod.rs` 的 `java_info`、`documented_at`、`package_info`、`Doc::render`，以及 `crates/classpath/src/sdk_docs` 和 `crates/engine/src/tools/code/navigation.rs`。源文件文档直接拼接 Markdown，参数有独立提前返回，类型和成员的外层链接由 Rust 符号与类型参数计算。需要分别核对未解析包、上下文、来源文件与配置，后续逐种展开正文与链接。
