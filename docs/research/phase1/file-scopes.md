# 从 PSI 元素确定查询范围

IU-263.8311.190。`get_symbol_info` 的引用、`analyze_calls` 的目标、两个检查入口里的 Java 引用都会向当前位置问可解析范围。搜索调用者还会向声明问使用范围。沿 `ResolveScopeManagerImpl`、扩展列表和 Java 包装类核对。数字为相应方法内的 JVM 指令偏移。本页记录范围如何形成，不把文件在范围内直接当成类名解析成功。

## 从元素到缓存键

`getResolveScope(element)` 先检查取消。目录在 34 用虚拟目录与 anyContext。文件为代码片段时 58 先取强制范围，有值立即返回。文件本身有上下文则 101 递归求上下文的范围，104 在需要时并入该文件。没有包含文件则 125 返回项目全范围。

`getPsiFileResolveScope` 先尊重 `FileResolveScopeProvider`。原文件非物理且 view provider 不对应真实文件时，在全范围基础上按需补文件。其余用当前 view provider 的虚拟文件与 `CodeInsightContextUtil.getCodeInsightContext(psiFile)` 查表。`getDefaultResolveScope(vFile)` 则断言文件有 PSI，传入 anyContext。`withFile` 用 `PsiSearchScopeUtil.isInScope` 判断是否缺这份 PSI，只有缺失才并入虚拟文件范围。

`myDefaultResolveScopesCache` 的键为 `FileWithContext` 记录对象，含虚拟文件和上下文。`ConcurrentFactoryMap` 底层是并发弱键、软值表，建值在阻塞读操作中执行。物理 PSI 变更前清全表，范围提供器或扩大器的扩展列表变化也会清表。键是在转换为原始文件之前形成。

`createScopeByFile` 的顺序如下。

1. 10 进入 `getEffective`。虚拟文件有不同的根原件时再找当前 PSI，沿 `getOriginalFile` 到自指，取原 PSI 的代码上下文，配合虚拟根原件形成有效输入。当前 PSI 缺失时记录错误并保留原输入，虚拟与 PSI 的原件不一致时有独立错误报告。
2. 72 调 `ResolveScopeProvider.getResolveScope(file, context, project)`。按实际扩展列表取第一个非 null。全为空则 `getInherentResolveScope` 先问文件索引。归模块时在 34、42 用文件的测试属性求模块依赖与库。非模块且在库内时 126 取库范围。其余在 69 取全范围，缺当前文件时另补。
3. 144 逐一问 `ResolveScopeEnlarger`，每一个非 null 结果都在 158 合并。最后若换过原件，且结果不含传入的复制文件，205、208 并入复制件自身。直接返回强制范围和文件自带范围的路径不经过这套建值。

## Java 提供器的分支

`JavaResolveScopeProvider` 的两参数重载传 anyContext。三参数路径要求 Java 语言类型或 Java 类文件类型。

* 对 Java 源文件，默认项目缺文件索引时在 85 只给当前文件。92、103 判断在内容根内但不在源码内时，找带上下文的 PSI。缺失或未通过 129 的 Java shebang 检查，137 返回单文件范围。`JavaPsiSingleFileSourceUtil` 仅接受 Java 文件。未载入内容的本地文件先读最多五个字符，检查开头为 `#!`，I/O 失败返回 false。其他情况看首节点，空 import 列表后为类时下到该类首子，要求行注释且同样以 `#!` 开头。
* 142 判断共享源码支持。开启且上下文既非 any 又非 default 时，仅从 `ModuleContext` 取模块，其他显式上下文得到 null。其余 190 从项目文件索引取模块。204 用 `LanguageLevelUtil` 先取模块自定义级别，无则用项目级别。211 查当前文件的 `TestSourcesFilter`，220 建模块依赖和库范围，229 套 Java 模块系统，243 最外层套 Java 版本过滤。
* 无模块且为轻量虚拟文件时，若其原 PSI 不同且为 class 文件，则在 312 按原 class 文件处理。直接的 class 文件在 334 走同一分支。`getClassFileScope` 在 18 取多版本目录对应的版本。只有找到版本且非默认项目时，40、47、58 依次取库范围、Java 模块系统和版本范围。普通 class 文件在这个提供器返回 null，后续提供器和固有范围仍可接手。

`TestSourcesFilter.isTestSources` 对实际列表短路取任一 true。`ProjectRootTestSourcesFilter` 在读操作中问 `ProjectFileIndex.isInTestSourceContent`。JS 插件的 `JsTestSourcesFilter` 转 `JsTestFileUtilsKt.tryIsTestFile`，要求有效、非目录、本地并有 JSFile PSI，先看文件命名，再看 `JSFileBaseImpl` 缓存数据或“可能为测试文件”的属性。该分支不能凭 Java 文件名里有 Test 就让它进入测试范围。

### 其他注册的影响边界

| 实现 | 进入或退出条件 |
|---|---|
| `GroovyResolveScopeProvider`、`GroovyConsoleResolveScopeProvider` | 前者要求 Groovy 语言和模块，资源根用运行范围，脚本另修正。后者取控制台选中的有效模块，依赖不足时可并入捆绑的 Groovy。 |
| `KotlinScriptResolveScopeProvider`、`ScriptDependenciesResolveScopeProvider` | 前者要求 Kotlin 文件类型、KtFile 和脚本定义。后者先排除普通库文件，只有存在脚本依赖且文件在脚本类或源码范围内才给单文件范围。 |
| `InspectionKtsResolveScopeProvider`、`ShResolveScopeProvider` | 前者限 Kotlin 二进制或 Kotlin 文件，依赖范围需存在且限制开关启用。后者限 shell 文件类型。 |
| `FlowJSResolveScopeProvider`、`JavaScriptResolveScopeProvider`、`TypeScriptResolveScopeProvider` | Flow 有 before 顺序，和 JS 查可扩展文件类型集合。其初始项为 JS、Flow、HTML、JSX，再收集 `IndexedFileTypeProvider`，列表变化丢弃延迟值。TS 有独立的类型或 scratch 判断。 |
| `ScratchResolveScopeEnlarger`、`NonClasspathResolveScopeEnlarger` | 前者对 scratch 加文件本身。后者要求非默认项目、既不在库类也不在内容根、扩展名 class 或 java。若某个 `NonClasspathClassFinder` 的根是该文件严格祖先，返回该 finder 全部根组成的范围。 |
| `BundledGroovyResolveScopeProvider`、`KotlinBuiltInsResolveScopeEnlarger`、`GradleBuildClasspathResolveScopeEnlarger` | 无模块且来自捆绑 Groovy JAR 时可并入该库和项目 SDK。Kotlin 以文件模块的平台是否有 common stdlib 决定是否补 builtins。Gradle 排除源码内容，命中 Gradle 类根的严格后代时才补其类根集合。 |

这些类来自构建 XML 和相应实现。列表受模块和插件动态启用状态影响。表中分组不表示运行时顺序。

## 解析时的两层 Java 包装

`JavaPlatformModuleSystemScope.create` 找当前文件的模块描述符，缺失或为 `LightJavaModule` 就返回原范围。实际包装器的 `compare(file1, file2)` 在当前模块失效时委托底层。两个文件都无描述符时也委托。只有第一项无描述符返回 +1，只有第二项无返回 −1。两项都是模块文件时委托，仅第一项为模块文件返回 +1，仅第二项为模块文件返回 −1。轻量模块不认作描述符文件。

两项描述符相等或模块名相同时在 185 委托。其余在 194、203 分别求当前模块对两项的 `JavaPsiModuleUtil.reads`，206 按第一布尔值与第二布尔值比较，非零就返回。相同时若第一项为当前模块返回 −1，若第二项为当前模块返回 +1，否则 256 委托。该包装器改变排序，不能直接用可读性把不可读文件从全集删除。

`JavaVersionBasedScope` 把低于 9 的语言级别归到 8。相等性和散列同时考虑父范围与归一化级别。`contains` 要求底层包含且通过 `checkMultiReleaseJar`。有实际代码上下文信息时，`contains(file, context)` 和 `getFileInfo` 也增加同一检查。没有上下文信息时原样返回。

1. 目录通过此附加检查。文件在 18 查 `JavaMultiReleaseUtil.findBaseFile`。只在归档根向上识别直接位于 `META-INF/versions/<数字>` 的版本根，要求 `LanguageLevel.forFeature` 支持且至少 9。映射方式是用版本根下相对路径在归档根找同路径文件。路径非法、不识别版本、没有对应基础文件，均可能得到 null。
2. 目标低于 9 时在 36 一带仅检查基础文件查找结果为 null。这里不会单凭路径带 versions 就拒绝。目标至少 9，查不到基础文件则用当前文件本身作起点。
3. 56 调 `findVersionSpecificFile`，非归档或无法取相对路径返回起点。归档中 `findFileImpl` 在 30、46 依次找 META-INF 和 versions。59 起从目标 feature 向下到 9，86 找版本目录，99 用起点相对归档根的路径查文件，111 第一个命中立即返回，112 再减一。都没有则返回起点。62 检查最终文件是否等于正在判断的文件。这里没有读取清单里的 Multi-Release 属性。
4. 可从代码推出一个边界。版本文件缺基础同路径文件时，起点自身的相对路径已带版本目录。它不会像存在基础文件时那样先还原成包路径。单靠“最高版本不大于目标”无法等价表达上述判断。这是静态推导，尚未比较真实响应。

## 反向使用范围

`ResolveScopeManagerImpl.getUseScope` 在 16 建全范围。目录直接作为待查目录。普通元素无包含文件或无虚拟文件时返回全范围。注入的 `VirtualFileWindow` 在 130、135 只取 delegate 文件范围，scratch 在 149、160 只取自身。其余取父目录，无目录也返回全范围。

* `findModule` 允许在共享源码开启且存在 view provider 时优先取 `ModuleContext`。其他情况仍回到项目文件索引。归模块的路径在 388 对**目录**问测试属性，400、408 分别返回 `moduleTestsWithDependentsScope` 或 `moduleWithDependentsScope`。方向和前面的解析范围相反。
* 不归模块时先问包含它的库和 SDK。二者都空才在 291 查 workspace 文件集，参数依次为尊重排除、不含内容与不可索引内容、包含外部、外部源码、不可索引外部、自定义种类。找到文件集或 305 的额外可索引文件集命中，返回全范围。
* 有库或 SDK，或者上述两类额外文件集都未命中，332 取 `LibraryScopeCache.getLibraryUseScope`。普通文件若不在所得范围内，365 并回文件本身。这个返回值仍可能被声明自己的可见性和引用搜索器收窄。

## Rust 对照和明确差异

对照 `76d1a4b` 下的 `crates/classpath/src/checks/hierarchy.rs::source_visible`、`compile_scope`、`calls/mod.rs::call_scope` 和 `documentation/scope.rs`。同文件、找不到起始 source set、找不到目标 source set 分别有早退，模块集合来自工程模型。需要把 IntelliJ 的文件身份、上下文和两种方向与该模型分别对应。

`crates/classpath/src/catalog.rs` 在识别 class 或 Java 文件之前，将以 `META-INF/` 和 `BOOT-INF/classes/META-INF/` 开头的条目转往可选资源路径并继续下一项。`resources.rs::record` 还会跳过以 `META-INF/versions/` 开头的路径。因此普通多版本 JAR 的版本类在此目录中没有参与上述选择的机会。这里确认的是两份实现的控制流差异，尚不能据此宣称某一入口在某个请求上实际返回了错误的类。

后续需分别沿模块订单、库与 SDK 的范围、模块图读取、文件索引、上下文缓存以及实际类查找器跟踪。
