# Java 高亮的访问器、错误状态和分派

上游为[普通高亮](general-highlighting.md)。同版 `intellij.java.analysis.impl.jar` 的 `com.intellij.codeInsight.daemon.impl.analysis.HighlightVisitorImpl` 与 `intellij.java.codeserver.highlighting.jar` 中 `com.intellij.java.codeserver.highlighting` 的收集器、访问器和 checker 一起核对。定义及产生位置见[Java 错误索引](java-error-kinds.md)。本页数字为 IU-263.8311.190 的 JVM 方法内字节偏移。

## 两次 PSI 分派

`HighlightVisitorImpl.analyze` 先在 `prepare` 创建一个持有当前文件与回调的 `JavaErrorCollector`。整文件分支 61 执行遍历，随后检查取消，有 Document 时 85 调 `UnusedImportsVisitor.collectHighlights`。局部分支 93 只执行遍历。finally 清空 collector。普通遍历复用同一个 collector，不能为每个节点重建。

1. 框架先调 `HighlightVisitorImpl.visit`，由 `element.accept(this)` 选择第一层访问方法。该类直接覆盖 `visitReferenceExpression` 令它走 `visitElement`。这一覆盖有实际作用，基础类 `JavaElementVisitor.visitReferenceExpression` 在参数检查后直接返回。不能假设所有基础方法都会走到 `visitElement`。
2. 第一层 `visitElement` 的 14 调 `JavaErrorCollector.processElement`。该方法对同一元素再调一次 `accept`，目标是 `JavaErrorVisitor`。它的 17 个 checker 各自持有同一个访问器。构造时保存项目、文件、`PsiUtil.getLanguageLevel`、元素工厂和 consumer。语言级别支持 MODULES 才查模块描述符。SDK 取 `JavaVersionService.getJavaSdkVersion`，空时从语言级别回推。`isApplicable` 使用语言级别，不能统一改为比较 SDK 版本。
3. 子类的 `super.visitX` 进入基础实现后仍会有虚调用。例如基础 `visitRecordComponent` 在 11 调 `visitVariable`，因而会回到子类的变量检查。基础 `visitExpression` 在 11 调 `visitElement`。下表列直接调用，遇到父类方法必须再看它分派到何处。

## 错误状态的生命周期

`JavaErrorVisitor.myHasError` 的显式写入只有两处。`report` 偏移 10 先置 true，16 至 29 枚举 `JavaErrorFilter`，命中抑制在 32 返回，否则在 38 通知回调。`visitElement` 调父类后，对非 ServerPageFile 检查 BAD_CHARACTER，**随后**才在 31 清零。因而错误进入 holder、在插件处被拦截、以及下一步是否继续检查属于三个不同决策。

* 访问器的 82 个 `visit…` 实现中直接调用 `hasErrorResults` 240 次。237 处后接 `ifne`，另 3 处是 `ifeq` 越过立即返回，分别在 `visitTemplate`、`visitMethodReferenceExpression`、`visitReferenceExpression`。没有统一的每节点入口清零。前一个节点的状态可以存留到下一个未经过重置的分支。`HighlightVisitorRunner` 对已接受的 ERROR 还会单独维护跳过父节点的集合。
* `visitMethodCallExpression` 开头 10 直接读状态，后续依次在 25、40、55、70、85、97 再检查。依次约束构造器调用问题、直接 super 抽象调用、枚举 super 构造、super 限定、方法调用、表达式通用检查、预览特性。直至 93 调 `visitExpression` 才可能经父类进入重置路径。如果前面已报错，就可能到不了 93。`visitDocComment` 也先查状态，分别控制未闭合注释和 Unicode 转义检查。
* `visitReferenceExpression` 在 11 主动进入 `visitElement`，16 执行 `doVisitReferenceElement`。无错误时进入 `visitExpression`，33 发现新错误则返回。有既存错误时走另一分支，不能把两次查询合并为方法入口的一次提前返回。42 调另一个 `resolveOptimised` 取全组候选。结果对象取数组唯一项，多项或零项使用 `JavaResolveResult.EMPTY`。本文件的局部变量检查自引用，未初始化且非模式变量的 final 变量另查重复写入，随后按状态查使用前初始化。方法名处还要查可访问性和静态作用域。
* 两个 `resolveOptimised` 都对 `PsiReferenceExpressionImpl` 使用 `OurGenericsResolver.INSTANCE` 和 `JavaResolveUtil.resolveWithContainingFile`，两个布尔量都为 true。数组重载对其他引用走 `multiResolve(true)`，单结果重载走 `advancedResolve(true)`。捕获索引未就绪时返回 null，区别于空候选或歧义。`doVisitReferenceElement` 在 null 时立刻返回，在 EMPTY 时仍调用 `ExpressionChecker.checkReference`。之后看引用列表、类型形参、抽象类创建、重复继承、内部类实例、泛型实参等分支。
* `visitTryStatement` 先取 `UnhandledExceptions.fromTryStatement`，存在未解析调用时返回。否则遍历 catch 参数，先查是否已被捕获，按错误状态再查异常是否会在 try 中抛出。`visitRecordComponent` 在父类处理后按状态依次查声明、访问器返回值、初始化。
* `ClassChecker.checkClassExtendsForeignInnerClass` 在 extends 或 implements 列表上创建内部递归访问器。`ClassChecker$1.visitReferenceElement` 对解析到的顶层容器自己的 private 内部类，在 82 读取错误定义、90 上报并停止遍历。另一分支要求目标为内部类、与原解析对象相同、有外部类、引用不在其范围内或当前类为 static。还要排除作用域已有所需实例以及构造器中存在限定创建的情况。185 读定义、197 上报并停。仅采集外层类会丢掉这两条路径。

## 从 report 到 HighlightInfo

* 静态 `com.intellij.lang.java.javaErrorFilter` 扩展中的 `LombokHighlightErrorFilter` 先要求工程有 Lombok。仅处理期待注解类型、下划线形式的未解决引用、特定 AnyAnnotation 数组期望值与下划线注解的类型冲突。再向上找注解参数名值对，去掉参数名从首个下划线起的后缀，核对 onConstructor、onMethod、onParam 和外层 Lombok 注解白名单。该处抑制早于 holder 过滤。
* `visitErrorElement` 在 15 先调 `JavaSyntaxErrorChecker.shouldHighlightErrorElement`。注释主体、标签、标签值、DOC_REFERENCE_HOLDER 直接父级中的问题不走这里。预期分号时排除不是真正语句的表达式语句。预期分号或逗号和右括号时检查前一个代码叶，字符串、字符或字符串模板末段只有起始引号或未正确闭合时抑制。预期 class 或 interface 时，若文本为 sealed、non-sealed、value 且跳过空白和注释后为类，也抑制。其余在 22 读取 `SYNTAX_ERROR`、29 上报。
* `HighlightVisitorImpl.reportError` 在 29 对语法错误再走项目 `HighlightErrorFilter`，任一否决就跳过。`JavaHighlightErrorFilter` 还区分 JetBrains Client 的 Java 元素，其他分支再询问语法错误检查器。在 48 取错误类型。普通和文件级错误映射为 ERROR，未处理异常与错误引用各有单独类型，严重度都是 ERROR。PENDING_REF 映射为 PENDING_REFERENCE，严重度 INFORMATION。
* 提示为空时同用描述。否则分别设置描述和带样式的转义提示。217 标记文件级问题，224、233 取并应用文本范围，242、245 设置跳转偏移。`JavaErrorKinds.SYNTAX_ERROR` 对零长且还在文档内、当前字符不是换行符 LF 的情况扩到一个 UTF-16 单元，否则回退到原范围。仍为零长且位于末尾或 LF 时，310 另标记行尾。默认访问器则按根语言在起点查元素文本，同时检查 CR 和 LF，不能套用到此分支。
* 之后遍历错误修复扩展，分别注册即时和延迟修复。期待表达式、未解析或歧义引用、访问受限、未知类及调用未解析等分支另选引用节点注册延迟修复。407 调 `create`，412 将结果交给 holder。是否已有修复会影响过滤。未用 import 在遍历后向同一 holder 追加。

## Rust 对应与索引范围

`76d1a4b` 的 `crates/inspect/src/source.rs`、`language.rs`、`calls/`、`exceptions/` 和 `flow/` 消费语法树、符号与类型结果。`Collector::source` 的文件级提前返回、`check_tree` 的子树遍历和 `Collector::add_from` 的输出筛选需要分别对照上面的访问顺序、访问器状态和结果可见性。不能仅根据终端消息倒推出错误类型或补抑制条件。

下表按方法列出 `hasErrorResults` **调用**的位置，早退表示结果为真时紧随其后的分支直接返回。末列取 checker 直接调用、访问器检查及分派方法、直接引用的错误定义，数字按 JVM 布局，分支互斥和循环均可能改变实际顺序。省略普通 getter、日志、参数检查等。每个被调方法内部的细分条件需要继续追踪，不把这个方法表作为完成验收的依据。

| JavaErrorVisitor 入口 | 查询错误标志的偏移 | 直接调用和错误定义读取位置 |
|---|---|---|
| `visitElement` | — | `super.visitElement` 11、`checkUnicodeBadCharacter` 26 |
| `visitErrorElement` | — | `super.visitErrorElement` 11、`JavaSyntaxErrorChecker.shouldHighlightErrorElement` 15、`SYNTAX_ERROR` 22、`report` 29 |
| `visitRecordComponent` | 15, 30, 45 | `super.visitRecordComponent` 11、`RecordChecker.checkRecordComponentWellFormed` 26、`RecordChecker.checkRecordAccessorReturnType` 41、`ControlFlowChecker.checkRecordComponentInitialized` 56 |
| `visitStatement` | 15 | `super.visitStatement` 11、`StatementChecker.checkNotAStatement` 26 |
| `visitTryStatement` | 15, 71 | `super.visitTryStatement` 11、`StatementChecker.checkExceptionAlreadyCaught` 67、`StatementChecker.checkExceptionThrownInTry` 87 |
| `visitBreakStatement` | 15 | `super.visitBreakStatement` 11、`StatementChecker.checkBreakTarget` 26 |
| `visitYieldStatement` | 15, 30 | `super.visitYieldStatement` 11、`SwitchChecker.checkYieldOutsideSwitchExpression` 26、`SwitchChecker.checkYieldExpressionType` 52 |
| `visitExpressionStatement` | — | `super.visitExpressionStatement` 11、`SwitchChecker.checkYieldExpressionType` 74 |
| `visitContinueStatement` | 15 | `super.visitContinueStatement` 11、`StatementChecker.checkContinueTarget` 26 |
| `visitTypeElement` | 15, 30, 45, 60, 75, 90 | `super.visitTypeElement` 11、`TypeChecker.checkIllegalType` 26、`TypeChecker.checkVarTypeApplicability` 41、`TypeChecker.checkArrayType` 56、`GenericsChecker.checkReferenceTypeUsedAsTypeArgument` 71、`GenericsChecker.checkWildcardUsage` 86、`checkPreviewFeature` 98 |
| `visitParameter` | 38, 53, 78, 105, 126, 141, 179 | `super.visitParameter` 11、`checkFeature` 49、`MethodChecker.checkVarArgParameterWellFormed` 64、`checkFeature` 101、`TypeChecker.checkMustBeThrowable` 122、`StatementChecker.checkCatchTypeIsDisjoint` 137、`GenericsChecker.checkCatchParameterIsClass` 152、`checkFeature` 175、`GenericsChecker.checkForEachParameterType` 191 |
| `visitAnnotation` | 15 | `super.visitAnnotation` 11、`checkFeature` 26、`AnnotationChecker.checkAnnotation` 34 |
| `visitPackageStatement` | 15, 30, 55 | `super.visitPackageStatement` 11、`AnnotationChecker.checkPackageAnnotationContainingFile` 26、`ClassChecker.checkPackageNotAllowedInImplicitClass` 41、`isApplicable` 48、`ModuleChecker.checkPackageStatement` 66 |
| `visitReceiverParameter` | — | `super.visitReceiverParameter` 11、`ReceiverChecker.checkReceiver` 19 |
| `visitNameValuePair` | — | `super.visitNameValuePair` 11、`AnnotationChecker.checkNameValuePair` 19 |
| `visitEnumConstant` | 15, 30, 45 | `super.visitEnumConstant` 11、`ClassChecker.checkEnumWithAbstractMethods` 26、`ExpressionChecker.checkUnhandledExceptions` 41、`ExpressionChecker.checkConstructorCall` 83 |
| `visitTemplateExpression` | 15, 30 | `super.visitTemplateExpression` 11、`ExpressionChecker.checkTemplateExpression` 26、`ExpressionChecker.checkUnhandledExceptions` 41 |
| `visitTemplate` | 23 早退 | `super.visitTemplate` 11、`checkFeature` 19、`STRING_TEMPLATE_VOID_NOT_ALLOWED_IN_EMBEDDED` 77、`report` 84 |
| `visitNewExpression` | 31, 65, 81, 96, 111, 126, 143, 158, 174, 189, 205 | `super.visitNewExpression` 11、`ClassChecker.checkIllegalInstantiation` 43、`ExpressionChecker.checkCreateInnerClassFromStaticContext` 77、`ClassChecker.checkAnonymousInheritFinal` 92、`ClassChecker.checkAnonymousInheritProhibited` 107、`ClassChecker.checkAnonymousSealedProhibited` 122、`ExpressionChecker.checkQualifiedNew` 139、`ExpressionChecker.checkUnhandledExceptions` 154、`ExpressionChecker.checkNewExpression` 170、`GenericsChecker.checkTypeParameterInstantiation` 185、`GenericsChecker.checkGenericArrayCreation` 201、`checkPreviewFeature` 213 |
| `visitComment` | 15, 27, 39 | `super.visitComment` 11、`checkShebangComment` 23、`checkUnclosedComment` 35、`checkIllegalUnicodeEscapes` 47 |
| `visitDocComment` | 10, 22 | `checkUnclosedComment` 18、`checkIllegalUnicodeEscapes` 30 |
| `visitFragment` | 20 | `super.visitFragment` 11、`checkIllegalUnicodeEscapes` 16、`LiteralChecker.checkFragmentError` 31 |
| `visitLiteralExpression` | 15, 54, 66 | `super.visitLiteralExpression` 11、`checkFeature` 50、`checkIllegalUnicodeEscapes` 62、`LiteralChecker.getLiteralExpressionParsingError` 77 |
| `visitTypeParameterList` | 30 | `checkFeature` 26、`GenericsChecker.checkTypeParametersList` 42 |
| `visitMethodReferenceExpression` | 162, 177, 276, 291, 341 早退, 377, 420, 454, 482, 498, 551, 567, 583, 612, 630 | `visitElement` 11、`checkFeature` 19、`toReportFunctionalExpressionProblemOnParent` 33、`ModifierChecker.reportAccessProblem` 131、`METHOD_REFERENCE_NOT_EXPECTED` 150、`report` 157、`FunctionChecker.checkMethodReferenceQualifier` 173、`ClassChecker.checkIllegalInstantiation` 272、`ExpressionChecker.checkUnhandledExceptions` 287、`GenericsChecker.checkGenericArrayCreation` 337、`GenericsChecker.checkParameterizedReferenceTypeArguments` 407、`ExpressionChecker.checkStaticInterfaceCallQualifier` 450、`FunctionChecker.checkRawConstructorReference` 465、`FunctionChecker.checkExtendsSealedClass` 494、`isIncompleteModel` 525、`LAMBDA_NOT_FUNCTIONAL_INTERFACE` 539、`report` 547、`FunctionChecker.checkMethodReferenceContext` 563、`FunctionChecker.checkFunctionalInterfaceTypeAccessible` 579、`FunctionChecker.checkMethodReferenceResolve` 608、`FunctionChecker.checkMethodReferenceReturnType` 626、`checkPreviewFeature` 646 |
| `visitThrowStatement` | 18 | `ExpressionChecker.checkUnhandledExceptions` 14、`visitStatement` 26 |
| `visitModifierList` | 34, 49, 64, 79, 153, 172, 190, 214, 235, 305, 321, 345, 361, 377, 393 | `super.visitModifierList` 11、`ClassChecker.checkConstructorCallsBaseClassConstructor` 45、`MethodChecker.checkMethodCanHaveBody` 60、`MethodChecker.checkMethodMustHaveBody` 75、`MethodChecker.checkStaticMethodOverride` 90、`MethodChecker.checkMethodWeakerPrivileges` 168、`MethodChecker.checkMethodOverridesFinal` 186、`MethodChecker.checkMethodIncompatibleReturnType` 205、`MethodChecker.checkMethodIncompatibleThrows` 231、`GenericsChecker.computeOverrideEquivalentMethodErrors` 252、`report` 274、`ClassChecker.checkDuplicateNestedClass` 317、`ClassChecker.checkClassMustBeAbstract` 341、`ClassChecker.checkClassDoesNotCallSuperConstructorOrHandleExceptions` 357、`ClassChecker.checkCyclicInheritance` 373、`MethodChecker.checkOverrideEquivalentInheritedMethods` 389、`GenericsChecker.computeOverrideEquivalentMethodErrors` 405、`report` 428 |
| `visitJavaFile` | 15, 30 | `super.visitJavaFile` 11、`ClassChecker.checkImplicitClassWellFormed` 26、`ClassChecker.checkDuplicateClassesWithImplicit` 41 |
| `visitJavaToken` | 22, 44, 60 | `super.visitJavaToken` 11、`checkFeature` 40、`ImportChecker.checkExtraSemicolonBetweenImportStatements` 56、`ControlFlowChecker.checkMissingReturn` 100 |
| `visitClassInitializer` | 15, 30, 45, 60, 75, 95 | `super.visitClassInitializer` 11、`ClassChecker.checkImplicitClassMember` 26、`ClassChecker.checkIllegalInstanceMemberInRecord` 41、`ClassChecker.checkThingNotAllowedInInterface` 56、`ClassChecker.checkInitializersInImplicitClass` 71、`ControlFlowChecker.checkUnreachableStatement` 91、`ControlFlowChecker.checkInitializerCompleteNormally` 106 |
| `visitField` | 15, 30 | `super.visitField` 11、`ClassChecker.checkIllegalInstanceMemberInRecord` 26、`ControlFlowChecker.checkFinalFieldInitialized` 41 |
| `visitMethodCallExpression` | 10, 25, 40, 55, 70, 85, 97 | `ExpressionChecker.checkConstructorCallProblems` 21、`ExpressionChecker.checkSuperAbstractMethodDirectCall` 36、`ClassChecker.checkEnumSuperConstructorCall` 51、`ClassChecker.checkSuperQualifierType` 66、`ExpressionChecker.checkMethodCall` 81、`visitExpression` 93、`checkPreviewFeature` 105 |
| `visitReturnStatement` | 15 | `super.visitReturnStatement` 11、`StatementChecker.checkReturnStatement` 26 |
| `visitReferenceParameterList` | 33, 92, 107 | `super.visitReferenceParameterList` 11、`checkFeature` 29、`checkFeature` 82、`GenericsChecker.checkParametersAllowed` 103、`GenericsChecker.checkParametersOnRaw` 118 |
| `visitIdentifier` | 54, 128, 144, 159, 175 | `StatementChecker.checkVariableAlreadyDefined` 33、`checkFeature` 50、`ExpressionChecker.checkUnnamedVariableDeclaration` 65、`ClassChecker.checkImplicitClassMember` 90、`checkFeature` 124、`ClassChecker.checkClassAlreadyImported` 140、`ClassChecker.checkClassRestrictedKeyword` 155、`GenericsChecker.checkUnrelatedConcrete` 171、`isApplicable` 185、`MethodChecker.checkUnrelatedDefaultMethods` 197、`ClassChecker.checkImplicitClassMember` 222、`MethodChecker.checkConstructorName` 241、`GenericsChecker.checkDefaultMethodOverridesMemberOfJavaLangObject` 266、`ExpressionChecker.checkUnderscore` 274 |
| `visitKeyword` | 15, 30, 64, 80, 138 | `super.visitKeyword` 11、`ClassChecker.checkStaticDeclarationInInnerClass` 26、`TypeChecker.checkIllegalVoidType` 41、`ModifierChecker.checkNotAllowedModifier` 76、`ModifierChecker.checkIllegalModifierCombination` 92、`MethodChecker.checkAbstractMethodInConcreteClass` 151、`ENUM_CONSTANT_MODIFIER` 166、`report` 173 |
| `visitLabeledStatement` | 15, 30 | `super.visitLabeledStatement` 11、`StatementChecker.checkLabelWithoutStatement` 26、`StatementChecker.checkLabelAlreadyInUse` 41 |
| `visitSwitchExpression` | 23, 43, 58 | `super.visitSwitchExpression` 11、`SwitchChecker.checkSwitchBlock` 19、`checkFeature` 39、`SwitchChecker.checkSwitchExpressionReturnTypeCompatible` 54、`SwitchChecker.checkSwitchExpressionHasResult` 69 |
| `visitSwitchStatement` | — | `super.visitSwitchStatement` 11、`SwitchChecker.checkSwitchBlock` 19 |
| `visitModule` | 15, 30, 45, 60, 75, 90 | `super.visitModule` 11、`checkFeature` 26、`ModuleChecker.checkFileName` 41、`ModuleChecker.checkFileDuplicates` 56、`ModuleChecker.checkDuplicateStatements` 71、`ModuleChecker.checkClashingReads` 86、`ModuleChecker.checkFileLocation` 101 |
| `visitProvidesStatement` | 25 | `super.visitProvidesStatement` 11、`isApplicable` 18、`ModuleChecker.checkServiceImplementations` 36 |
| `visitRequiresStatement` | 25, 53 | `super.visitRequiresStatement` 11、`isApplicable` 18、`ModuleChecker.checkModifiers` 49、`ModuleChecker.checkModuleReference` 64 |
| `visitPackageAccessibilityStatement` | 25, 40, 55 | `super.visitPackageAccessibilityStatement` 11、`isApplicable` 18、`ModuleChecker.checkHostModuleStrength` 36、`ModuleChecker.checkDuplicateModuleReferences` 51、`ModuleChecker.checkPackageReference` 66 |
| `visitModuleStatement` | 15 | `super.visitModuleStatement` 11、`checkPreviewFeature` 23 |
| `visitUsesStatement` | 25 | `super.visitUsesStatement` 11、`isApplicable` 18、`ModuleChecker.checkServiceReference` 41 |
| `visitImportModuleStatement` | 15, 30, 45 | `super.visitImportModuleStatement` 11、`checkFeature` 26、`ImportChecker.checkImportModuleInModuleInfo` 41、`ModuleChecker.checkModuleReference` 56 |
| `visitImportStaticReferenceElement` | — | `ImportChecker.checkImportStaticReferenceElement` 14 |
| `visitImportStatement` | 15, 30 | `super.visitImportStatement` 11、`ImportChecker.checkSingleImportClassConflict` 26、`checkPreviewFeature` 38 |
| `visitResourceList` | 15 | `super.visitResourceList` 11、`checkFeature` 26 |
| `visitResourceVariable` | 15, 30 | `super.visitResourceVariable` 11、`StatementChecker.checkTryResourceIsAutoCloseable` 26、`ExpressionChecker.checkUnhandledCloserExceptions` 41 |
| `visitResourceExpression` | 15, 30, 45, 60 | `super.visitResourceExpression` 11、`checkFeature` 26、`StatementChecker.checkTryResourceIsAutoCloseable` 41、`ExpressionChecker.checkUnhandledCloserExceptions` 56、`ExpressionChecker.checkResourceVariableIsFinal` 71 |
| `visitImportStaticStatement` | 23, 38, 99 | `visitElement` 11、`checkFeature` 19、`ImportChecker.checkStaticOnDemandImportResolvesToClass` 34、`GenericsChecker.checkClassSupersAccessibility` 95、`checkPreviewFeature` 107 |
| `visitClass` | 23, 38, 53, 68, 83, 98, 113, 128, 143, 158, 173 | `super.visitClass` 11、`ClassChecker.checkDuplicateTopLevelClass` 34、`ClassChecker.checkMustNotBeLocal` 49、`ClassChecker.checkClassAndPackageConflict` 64、`ClassChecker.checkPublicClassInRightFile` 79、`ClassChecker.checkSealedClassInheritors` 94、`ClassChecker.checkSealedSuper` 109、`ClassChecker.checkImplicitThisReferenceBeforeSuper` 124、`GenericsChecker.checkInterfaceMultipleInheritance` 139、`GenericsChecker.checkClassSupersAccessibility` 154、`RecordChecker.checkRecordHeader` 169、`GenericsChecker.checkTypeParameterOverrideEquivalentMethods` 184 |
| `visitVariable` | 91, 106 | `super.visitVariable` 11、`checkFeature` 87、`TypeChecker.checkVarTypeApplicability` 102、`TypeChecker.checkVariableInitializerType` 117 |
| `visitReferenceExpression` | 21, 33 早退, 125, 192, 209, 330, 387, 402, 432, 452, 484, 511, 528 | `visitElement` 11、`doVisitReferenceElement` 16、`visitExpression` 29、`resolveOptimised` 42、`ExpressionChecker.checkVarTypeSelfReferencing` 153、`ControlFlowChecker.checkFinalVariableMightAlreadyHaveBeenAssignedTo` 205、`ControlFlowChecker.checkVariableInitializedBeforeUsage` 222、`ExpressionChecker.checkAmbiguousMethodCallIdentifier` 280、`ExpressionChecker.checkAmbiguousMethodCallArguments` 326、`GenericsChecker.checkClassSupersAccessibility` 383、`GenericsChecker.checkMemberSignatureTypesAccessibility` 398、`isApplicable` 416、`PatternChecker.checkPatternVariableRequired` 428、`ExpressionChecker.checkExpressionRequired` 448、`ExpressionChecker.checkIllegalForwardReferenceToField` 480、`GenericsChecker.checkAccessStaticFieldFromEnumConstructor` 497、`ExpressionChecker.checkUnqualifiedSuperInDefaultMethod` 507、`ExpressionChecker.checkClassReferenceAfterQualifier` 524、`checkPreviewFeature` 544 |
| `visitArrayInitializerExpression` | 15, 42 | `super.visitArrayInitializerExpression` 11、`ExpressionChecker.checkArrayInitializerApplicable` 26、`GenericsChecker.checkGenericArrayCreation` 59 |
| `visitPatternVariable` | — | `super.visitPatternVariable` 11、`PatternChecker.checkDeconstructionVariable` 19 |
| `visitDeconstructionPattern` | — | `super.visitDeconstructionPattern` 11、`PatternChecker.checkDeconstructionPattern` 19 |
| `visitDeconstructionList` | — | `super.visitDeconstructionList` 11、`PatternChecker.checkMalformedDeconstructionPatternInCase` 38 |
| `visitInstanceOfExpression` | 15, 30, 45 | `super.visitInstanceOfExpression` 11、`ExpressionChecker.checkInstanceOfApplicable` 26、`GenericsChecker.checkInstanceOfGenericType` 41、`isApplicable` 55、`isApplicable` 65、`PatternChecker.checkInstanceOfPatternSupertype` 76 |
| `visitConditionalExpression` | — | `super.visitConditionalExpression` 11、`ExpressionChecker.checkAssignability` 148 |
| `visitLambdaExpression` | 36, 61, 78, 105, 121, 159, 180, 200 | `checkFeature` 14、`toReportFunctionalExpressionProblemOnParent` 28、`LAMBDA_NOT_EXPECTED` 50、`report` 57、`FunctionChecker.checkConsistentParameterDeclaration` 72、`FunctionChecker.checkExtendsSealedClass` 101、`FunctionChecker.checkInterfaceFunctional` 117、`FunctionChecker.checkFunctionalInterfaceTypeAccessible` 133、`LAMBDA_TYPE_INFERENCE_FAILURE` 148、`report` 155、`FunctionChecker.checkLambdaTypeApplicability` 176、`FunctionChecker.checkParametersCompatible` 196、`ControlFlowChecker.checkUnreachableStatement` 235 |
| `visitTypeCastExpression` | 15, 30 | `super.visitTypeCastExpression` 11、`ExpressionChecker.checkIntersectionInTypeCast` 26、`ExpressionChecker.checkInconvertibleTypeCast` 41 |
| `visitReferenceElement` | 45, 75, 91, 107 | `resolveOptimised` 21、`doVisitReferenceElement` 29、`SwitchChecker.checkLocalClassReferencedFromAnotherSwitchBranch` 71、`GenericsChecker.checkRawOnParameterizedType` 87、`ExpressionChecker.checkAmbiguousConstructorCall` 103、`checkPreviewFeature` 122 |
| `visitSwitchLabelStatement` | 15, 30 | `super.visitSwitchLabelStatement` 11、`SwitchChecker.checkCaseStatement` 26、`SwitchChecker.checkGuard` 41 |
| `visitSwitchLabeledRuleStatement` | 15, 30 | `super.visitSwitchLabeledRuleStatement` 11、`SwitchChecker.checkCaseStatement` 26、`SwitchChecker.checkGuard` 41 |
| `visitReferenceList` | 48, 63, 78, 93, 108 | `super.visitReferenceList` 11、`AnnotationChecker.checkAnnotationDeclaration` 44、`ClassChecker.checkExtendsAllowed` 59、`ClassChecker.checkImplementsAllowed` 74、`ClassChecker.checkClassExtendsOnlyOneClass` 89、`ClassChecker.checkPermitsList` 104、`GenericsChecker.checkGenericCannotExtendException` 119 |
| `visitClassObjectAccessExpression` | 15 | `super.visitClassObjectAccessExpression` 11、`GenericsChecker.checkClassObjectAccessExpression` 26 |
| `visitExpression` | 33, 48, 63, 78, 115, 131, 165, 215, 271, 286, 301, 317 | `super.visitExpression` 14、`AnnotationChecker.checkConstantExpression` 44、`ExpressionChecker.checkMustBeBoolean` 59、`StatementChecker.checkAssertStatementTypes` 74、`StatementChecker.checkSynchronizedStatementType` 89、`ExpressionChecker.checkArrayInitializer` 127、`ExpressionChecker.checkValidArrayAccessExpression` 154、`TypeChecker.checkMustBeThrowable` 211、`ExpressionChecker.checkAssignability` 266、`StatementChecker.checkForeachExpressionTypeIsIterable` 282、`ExpressionChecker.checkVariableExpected` 297、`ExpressionChecker.checkConditionalExpressionBranchTypesMatch` 313、`ControlFlowChecker.checkCannotWriteToFinal` 328 |
| `visitExpressionList` | — | `super.visitExpressionList` 11、`resolveOptimised` 54、`ExpressionChecker.checkAmbiguousMethodCallArguments` 144 |
| `visitAnnotationArrayInitializer` | — | `super.visitAnnotationArrayInitializer` 11、`AnnotationChecker.checkArrayInitializer` 19 |
| `visitParameterList` | 15 | `super.visitParameterList` 11、`AnnotationChecker.checkAnnotationMethodParameters` 26 |
| `visitForStatement` | — | `StatementChecker.checkForStatement` 14 |
| `visitTypeTestPattern` | — | `super.visitTypeTestPattern` 11、`checkFeature` 31 |
| `visitAssignmentExpression` | 15, 30, 45 | `super.visitAssignmentExpression` 11、`ExpressionChecker.checkAssignmentCompatibleTypes` 26、`ExpressionChecker.checkAssignmentOperatorApplicable` 41、`ExpressionChecker.checkOutsideDeclaredCantBeAssignmentInGuard` 61 |
| `visitPolyadicExpression` | 15 | `super.visitPolyadicExpression` 11、`ExpressionChecker.checkPolyadicOperatorApplicable` 26 |
| `visitUnaryExpression` | 15, 30 | `super.visitUnaryExpression` 11、`ExpressionChecker.checkUnaryOperatorApplicable` 26、`ExpressionChecker.checkOutsideDeclaredCantBeAssignmentInGuard` 46 |
| `visitUnnamedPattern` | — | `super.visitUnnamedPattern` 11、`checkFeature` 19 |
| `visitSuperExpression` | 18, 34 | `ExpressionChecker.checkSuperExpressionInIllegalContext` 14、`ExpressionChecker.checkMemberReferencedBeforeConstructorCalled` 30、`visitExpression` 42 |
| `visitThisExpression` | 30, 46 | `ExpressionChecker.checkThisExpressionInIllegalContext` 26、`ExpressionChecker.checkMemberReferencedBeforeConstructorCalled` 42、`visitExpression` 54 |
| `visitMethod` | 22, 74, 94, 118, 133, 148, 163, 178 | `super.visitMethod` 11、`checkFeature` 70、`MethodChecker.checkDuplicateMethod` 90、`ClassChecker.checkThingNotAllowedInInterface` 114、`RecordChecker.checkRecordAccessorDeclaration` 129、`RecordChecker.checkRecordConstructorDeclaration` 144、`MethodChecker.checkConstructorInImplicitClass` 159、`MethodChecker.checkConstructorHandleSuperClassExceptions` 174、`ControlFlowChecker.checkUnreachableStatement` 194 |
| `visitAnnotationMethod` | 102 | `AnnotationChecker.checkMemberValueType` 38、`AnnotationChecker.checkValidAnnotationType` 61、`AnnotationChecker.checkCyclicMemberType` 90、`AnnotationChecker.checkClashesWithSuperMethods` 98、`MethodChecker.checkDuplicateMethod` 120 |
