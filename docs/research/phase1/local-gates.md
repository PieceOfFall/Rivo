# 访问器创建前后的方法分派

IU-263.8311.190。由[局部执行](local-execution.md)追 [isAvailableForFile、requiredFeatures、inspectionStarted 和 inspectionFinished 的逐项表](local-gates.tsv)。用短名连接[声明和归档](inspection-dispatch.tsv)。逐个匹配实例方法的 JVM 描述符，沿实际继承链从派生类开始找方法体。表中 `?` 是 PyVulnerableApiCodeInspection 缺失父类导致无法定位，`-` 是无 requiredFeatures 声明或空集合。

## Java 与通用入口

* 1,004 条沿用 LocalInspectionTool.isAvailableForFile 的 true，878 条进入 AbstractBaseJavaLocalInspectionTool。后者迭代 requiredFeatures，任一 [PsiUtil.isAvailable](java-features.md) 为假就退出，空集合通过。770 条沿用空集，108 条非空，共 35 种 Java 特性。对非空项逐个核实 getstatic 字段、Set.of 描述符及大小，featureOffsets 为各自方法内部取常量的偏移。列出的是取值顺序，Set.of 的遍历不保证同序。Convert2MethodRef、MethodRefCanBeReplacedWithLambda 同时要求 LAMBDA_EXPRESSIONS 和 METHOD_REFERENCES。其余非空项各一个。
* 642 个 [InspectionGadgets 访问器](gadgets-visitors.md)中 37 个要求非空特性。该门槛早于 shouldInspect。EqualsReplaceableByObjectsCall、ObjectsEqualsCanBeSimplified 依赖 OBJECTS_CLASS。RedundantEmbeddedExpression 和 StringTemplateMigration 依赖 STRING_TEMPLATES。ForEachWithRecordPatternCanBeUsed 依赖 RECORD_PATTERNS_IN_FOR_EACH。
* JavaPrintToLogpoint 虽然也继承 requiredFeatures 空集合，但覆写文件判断，要求 PsiJavaFile 且排除 PsiCodeFragment。KotlinPrintToLogpoint 要 KtFile、非片段且显式平台 JVM。文件通过只是候选。[Rust 对应实现](../../../crates/inspect/src/console.rs)还需分别核对调用解析、已有断点和后续可执行行。
* SpringAutowiredFieldsWarningInspection 只排除 ProjectRootsUtil.isInTestSource，虚拟文件为空时该帮助方法返回 false，否则查 isInTestSourceContent。建访问器才问模块版本。SpringRequestPatternFormat 从 ModuleUtil.findModuleForPsiElement 取模块，缺失退出，要求 Spring Security 至少 7.0.0 且 spring.mvc.pathmatch.matching-strategy 属性不等于 ant_path_matcher。SpringSecurityUtil 对已销毁模块或默认项目返回 null。按 org.springframework.security:spring-security-core 取版本，倒序找首个版本不大于库版本的枚举，按模块缓存，依赖 JavaLibraryModificationTracker。PathVariableKotlinRouterDsl 要 KtFile、有模块、包含 Spring MVC 或 WebFlux 库。
* Groovy 的 BaseInspection 占 119 条。GrInspectionUIUtil 从工具类取可禁用文件类型，空集或没有 VirtualFile 直接允许。除去显式允许的名称后，只要 FileTypeRegistry 命中剩余类型就拒绝。
* Gradle 的 7 个 UAST 工具和 1 个 Properties 工具按 PsiFile.language 取 GradleDslInspectionProvider，找不到返回 false。八个接口缺省均 false。Groovy 覆写命名参数与冗余 Kotlin 标准库两项，要求扩展名 gradle。Kotlin 对命名参数、冗余标准库、apply plugin、重复依赖、任务缺描述、重复仓库要求 KtFile 和 gradle.kts，检查 build 脚本中仓库声明则精确比较 build.gradle.kts。两种语言的冗余标准库还排除 kotlin.stdlib.default.dependency 值为字符串 false 的文件。Properties 仅实现最新次版本判断，按虚拟文件大小写敏感性比 gradle-wrapper.properties。

## 会话回调

2,251 项的 inspectionStarted(LocalInspectionToolSession, boolean) 走 LocalInspectionTool 空方法。inspectionFinished(session, holder) 有 2,249 项走基类空方法，另有两个实现。该计数仅指静态 localInspection 直接声明，没有把全局转局部、动态脚本和组内子项混入。

* SSBasedInspection 从 session 取 COMPILED_PATTERNS，非空才 checkInCompiledPatterns。cleanup 还清 mySessionProfile 和 myCompiledPatterns。
* JSUnusedGlobalSymbolsInspection 仅在自身的 myOnTheFly 为假时读候选集，读动作中搜索未使用符号，逐个拿描述符和相对范围。另一项缺父类，不把其钩子视作空。

## 其他声明的首层条件

以下定位到各自入口，不代表已解析所有插件内部设置。

* KotlinApplicableInspectionBase 的 198 项只接受 KtFile。ImmutableCollectionLikeProperty 与 JpaImmutableNotNullableProperty 的覆写先查父方法，再查元素模块及 JpaUtil.isJpaAvailable。AbstractKotlinCompilerPluginInspection 的 4 项需要高级设置 kotlin.enable.autoconfiguration，再调用 Companion。另有 KotlinRedundantDefaultConstructorJpaCompilerPlugin、RedundantOpenModifierJpaCompilerPlugin 和 RedundantOpenModifierAllOpenCompilerPlugin 直接调 Companion。共享函数检查未编译 KtFile、模型完整、能找到模块，在含测试的模块依赖和库作用域中用 RELIABLE_DATA_ONLY 查 Kotlin JVM runtime，最后才问各自模块谓词。
* CollapseCollectionLiteralChainCall、ConvertCollectionLiteralToFunctionCall、ConvertCollectionLiteralToTypeOfExpression、ConvertToCollectionLiterals、ConvertTypeOfToCollectionLiteral 需要 KtFile 及 CollectionLiterals。ConvertToExplicitBackingFields 需要 KtFile 和 ExplicitBackingFields。ConvertDataClassToValueClass 要求父方法通过并支持 FullValueClasses。RedundantContextSensitiveResolutionQualifier 读 ContextSensitiveResolutionUsingExpectedType。ReplaceWithCallWithContextCall 和 UnusedContextParameterCall 读 ContextParameters，后者还查父方法。
* RedundantDestructuringRename、RedundantDestructuringUnderscore 要求 NameBasedDestructuring。CustomComponentDestructuringMigration 还要不支持 DeprecateNameMismatchInShortDestructuringWithParentheses。DestructingShortFormNameMismatch 在此基础上还排除 EnableNameBasedDestructuringShortForm。RedundantUnitExpression 和 RemoveRedundantQualifierName 要求非注入视图，或为 InjectedFileViewProvider 且至少一个分析扩展允许。KotlinOptionsToCompilerOptions 要 KtFile 的实际虚拟文件，排除 settings.gradle.kts，要求后缀 .gradle.kts 且 Kotlin 版本至少 2.0.0。
* BaseGitHubActionInspection 及两个 JobDependency 检查要求 github.actions.support.enabled。原文件的虚拟文件需为 yml 或 yaml 的普通文件。前者接受名为 action 的文件或工作流，后两者只认工作流。路径中首次出现 /workflows 的位置须晚于首次出现的 .github/。GitLabCiInspectionBase 要求 gitlab.ci.editor.support 开启，虚拟文件名满足 GitLabCiFilesKt 的完整名字正则，匹配以 .gitlab-ci 加可选点后缀再接 .yaml 或 .yml 结尾的名字。
* DevcontainerFolder 取虚拟文件名，接受 .devcontainer.json 或 devcontainer.json。HttpRequestAmbiguityEncoding 要求 HttpRequestPsiFile。MongoJSExtDeprecation 检查 MongoJSExternalLanguage。MarkdownLazyBlockQuoteContinuation 要求有 MarkdownCompatibilityChecker 接受该语言且视图文件名不以 AirPrompt 开头，同版默认检查 MarkdownLanguage。VueMissingComponentImport 先从原文件取虚拟文件，缺失才要求 VueFile 本身，文件名以 .vue 结尾或命中一个 Vue 文件名关联器。

`crates/inspect/src/lib.rs` 还需区分文件判断、工具是否启用、访问器是否为空和会话完成。首层可用性只是其中一项。
