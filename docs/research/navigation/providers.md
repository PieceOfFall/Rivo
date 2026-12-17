# 哪些提供器能在 Java 工程里产生名称

IDEA 把扩展点注册、名称枚举、取元素、找调用层级提供器分开处理。Java 工程可以有非 Java 导航结果。另一语言的插件被装载，也不等于它在某次请求中贡献过候选。复核时需要保留安装包、活动模型、搜索范围、SDK 及命中的 PSI 种类。

## 这次安装里的入口

在 `ContributorsBasedGotoByModel.processContributorNames` 返回前的 BCI 66 记录贡献器的实际类型和用来过滤的名称集合大小。在本次完整安装中，类模型观测到 6 个不同运行时类型，符号模型观测到 28 个，两个模型合并后为 32 个。映射到 31 个顶级类文件，差值来自两个嵌套的 Java 贡献器。表中“两个”表示同一运行时类在两个模型中都被观测到。

| 模型 | 观测到的类型 | 入口或名称来源 |
|---|---|---|
| 类 | `DefaultClassNavigationContributor` | Java 类短名缓存 |
| 类 | `KotlinGotoClassContributor` | Kotlin 类 |
| 类 | `JavaScriptClassContributor` | `JSClassIndex` |
| 类 | `LspGoToClassContributor` | LSP 工作区符号 |
| 两个 | `KotlinGotoFacadeClassContributor`、`KotlinGotoTypeAliasContributor` | Kotlin 文件门面短名、类型别名 |
| 符号 | `DefaultClassNavigationContributor$ForSymbolNavigationContributor` | 符号模型中的类 |
| 符号 | `DefaultMethodNavigationContributor`、`DefaultFieldNavigationContributor`、`JavaModuleNavigationContributor` | Java 方法、字段与模块名 |
| 符号 | `DefaultSymbolNavigationContributor$JavadocSeparatorContributor` | Javadoc 分隔符扩展 |
| 符号 | `KotlinGotoClassSymbolContributor`、`KotlinGotoPropertySymbolContributor`、`KotlinGotoFunctionSymbolContributor`、`KotlinGotoJvmNameSymbolContributor` | 类、属性、函数与 JVM 名称注解 |
| 符号 | `JavaScriptSymbolContributor`、`JsTestNameGoToSymbolProvider` | JavaScript 符号与测试名索引 |
| 符号 | `LspGoToSymbolContributor`、`GroovyGoToSymbolContributor` | LSP 工作区符号与 Groovy 字段、方法等 |
| 符号 | `SqlGoToSymbolContributor`、`HttpRequestChooseByNameContributor` | SQL 表、列和其他名称索引，HTTP 请求索引 |
| 符号 | `GotoSpringBeanProvider`、`CdiGotoSymbolProvider` | Spring 模型和 CDI 名称 |
| 符号 | `Angular2GotoSymbolContributor`、`HtmlGotoSymbolProvider` | Angular 指令等，HTML 标签 ID |
| 符号 | `CssGotoSymbolContributor`、`LessGotoSymbolContributor`、`PostCssGotoSymbolContributor`、`SassScssGotoSymbolContributor` | 样式类、ID、自定义属性、变量和混入等 |
| 符号 | `EditorConfigGoToSymbolContributor`、`GotoSymbolContributor`、`XsltChooseByNameContributor` | EditorConfig、RELAX NG、XSLT 文件索引 |

表里的分组依据实际注册和入口调用。它不表示已为每个扩展构造一个可运行的外部服务、数据库或框架工程。`trace_checks.py` 和 [Rust 观察器](../../../tools/compat/navigation/reference/rust/observe) 可复核当前样本的实际贡献器。切换 IDE 产品、启用不同插件、更改 SDK 或在索引期间重复请求，必须重新检查贡献器和它们的有效范围。

## SDK 中的 JavaScript

1. `JSNamedObjectStubBase` 在建立存根时保存元素类型的 `shouldIndexSymbol` 结果。索引阶段按这个标志和名称写入 `JS_SYMBOL_INDEX_2_KEY`，另外区分全局和非全局项。变量排除局部变量。函数表达式类型有 ES 模块默认导出的单独条件。`JSQualifiedObjectStubBase` 还有针对 `module.exports` 的判断。不能把任意文本中的同名标识符都作为导航候选。
2. `JavaScriptSymbolContributor.doProcessNames` 在指定作用域和文件过滤器下枚举 `JS_SYMBOL_INDEX_2_KEY`。取得同名元素时，`JSClassResolver.processElementsByNameIncludingImplicit` 检查直接 PSI 与隐式元素提供者的索引数据。支持隐式元素的提供者还会在其列表中逐项核对名称。
3. `JSHierarchyUtils.getJSFunction` 从元素自身向上寻找最近的函数项、可有初始化器的元素或引用。引用要先解析，函数项可直接使用。初始化器必须本身是函数项才可用于调用层级。搜索锚点、展示文字和进入层级的函数可能来自不同对象。
4. 名称比对与候选优先级仍由 [MCP 的调用目标解析](call-target.md) 决定。把一个歧义条目里的展示名复制回请求也可能因解析规则得到不同结果。

### Temurin 8u514

`analyze_calls` 查询 `start.start(stage)` 选中 `jdk/nashorn/internal/runtime/resources/fx/bootstrap.js` 的 `start`。它来自 `jre/lib/ext/nashorn.jar`，`search_symbol` 包含外部结果时可以看到 `JSPropertyImpl` 对应的第 41 行第 5 列至第 61 行第 6 列。测试项目本身无需有 JavaScript 文件。把查询换成 `start#start(stage)` 会改变前面的按点切分阶段，即使后面的名称比较也会尝试把 `#` 换成点。

### Temurin 21 和 25

先检查 `java.lang.Object` 与 `java.util.regex.MatchResult` 都能在外部范围中解析，再对同一工程查询 `start`。实机在 21 和 25 上分别给出 77 和 79 个候选。数字只描述该工程和当次 SDK。两套 SDK 都出现下列来源。

* `<anonymous>(window, noGlobal).start()` 来自 `jdk.javadoc` 模块中的 `jquery-3.7.1.js`。这是 `JSDefinitionExpressionImpl`。以整个展示文字重新查找时，这两个 SDK 上都报告没有可调用目标。名称中的首个左括号在解析阶段已有含义。
* `Replacement.start()` 是局部记录类，JVM 文件名含 `Replace$1Replacement.class`。实机导航至外围的 `Replace.class`。21 位于 `jdk/javadoc/internal/doclets/toolkit/taglets/snippet`，25 位于 `jdk/javadoc/internal/doclets/formats/html/taglets/snippet`。这条记录不来自 JavaScript。

不能用主机的启动 JDK 推断项目的索引内容。没有配置项目 SDK 的对照运行即使能打开工程，也不会产生相同的候选。过滤第三方代码、只返回项目成员或按语言裁剪的策略需要与严格重放分开。
