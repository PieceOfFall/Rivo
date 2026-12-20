# 首录诊断与检查注册

[输入摘要](inputs.md)所列六份 lint_files 清单共返回 2,259 条诊断。2,237 条有 inspectionId，合计 109 个值。Guava 有 22 条不带该字段，其中 21 条是语法类消息，1 条是未使用导入。这里按原字段计数，未给它们推定 ID。没有内容的超时项仍在首录分母内。

## 注册来源

1. 查看目标构建 lib 与 plugins 下的归档 XML，共提取到 2,252 个 localInspection 和 56 个 globalInspection 声明。[完整声明表和分派方法](inspection-dispatch.md)按类文件逐项核对。这是静态声明数。插件是否加载、扩展可用性、是否启用以及适用文件另行判断。
2. InspectionToolRegistrar 先读 InspectionToolProvider，再登记本地和全局扩展。InspectionToolRegistrarKt.registerInspection 先检查短名重复，再对非内部运行过滤 internal，按扩展记录创建工具的工厂。动态增加和移除有单独回调。提供器通过 getInspectionClasses 枚举，不能只扫 XML 就断言注册已经穷尽。
3. InspectionEP.getShortName 优先使用声明值，否则取实现类的简单名并调用 InspectionProfileEntry.getShortName，依次去掉 Inspection 和 InspectionBase 后缀。首录中 108 项有明确短名，另 1 项为 RegExpRedundantEscapeInspection 生成的 RegExpRedundantEscape。109 项均唯一对应声明。其中 103 个本地、6 个全局。全局声明所提供的局部实现见[全局到局部](global-local.md)。
4. 109 个实现类位于 15 个归档，连同内部类共 409 个 class 文件。已用同版 REA 清单逐个核对并取得可读实现。缓存命中时先核实整个归档哈希和 REA 的成员清单，再读取清单中的成员，比对长度并单独记录和复核 SHA-256。实现归档和声明文件可能不同。这里只给出入口位置，不能据此认定规则的算法、下游依赖或行为已经验证。

## 按实现定位

以下计数依次为 Jackson、Guava、Commons Lang、MyBatis、若依、PetClinic。全部 109 项都在 XML 声明 enabledByDefault 为 true。级别保留声明值，实际输出还取决于配置和高亮类型。“缺省”和“空”区分未给出 language 与显式空串。编号对应下方的声明文件与实现归档。

| 标识 | 六项目计数 | 类型 | 语言 | 默认级别 | 声明 / 实现 | 实现类 |
|---|---|---|---|---|---|---|
| unused | 237 · 202 · 25 · 43 · 26 · 1 | 全局 | JAVA | WARNING | D8 / A2 | `com.intellij.codeInspection.deadCode.UnusedDeclarationInspection` |
| DuplicatedCode | 46 · 22 · 29 · 1 · 2 · 0 | 本地 | 空 | WEAK WARNING | D1 / A13 | `com.jetbrains.clones.DuplicateInspection` |
| JavadocBlankLines | 5 · 47 · 47 · 0 · 1 · 0 | 本地 | JAVA | WARNING | D10 / A2 | `com.intellij.codeInspection.javaDoc.JavadocBlankLinesInspection` |
| UnnecessaryModifier | 68 · 0 · 0 · 0 · 30 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.style.UnnecessaryModifierInspection` |
| JavadocDeclaration | 1 · 50 · 0 · 0 · 33 · 4 | 本地 | JAVA | WARNING | D10 / A2 | `com.intellij.codeInspection.javaDoc.JavadocDeclarationInspection` |
| ClassOverriddenAtRuntime | 0 · 0 · 0 · 0 · 87 · 0 | 本地 | JAVA | WARNING | D10 / A1 | `com.intellij.codeInspection.jps.ClassOverriddenAtRuntimeInspection` |
| UnnecessaryBoxing | 8 · 0 · 73 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.migration.UnnecessaryBoxingInspection` |
| Convert2Diamond | 32 · 29 · 0 · 0 · 10 · 1 | 本地 | JAVA | WARNING | D10 / A1 | `com.intellij.codeInspection.ExplicitTypeCanBeDiamondInspection` |
| DeprecatedIsStillUsed | 1 · 2 · 53 · 7 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A1 | `com.intellij.codeInspection.DeprecatedIsStillUsedInspection` |
| UnnecessaryUnicodeEscape | 0 · 7 · 52 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.internationalization.UnnecessaryUnicodeEscapeInspection` |
| ProtectedMemberInFinalClass | 45 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A2 | `com.siyeh.ig.classlayout.ProtectedMemberInFinalClassInspection` |
| ConstantValue | 18 · 2 · 14 · 5 · 1 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.dataFlow.ConstantValueInspection` |
| UnnecessaryUnboxing | 9 · 4 · 26 · 1 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.migration.UnnecessaryUnboxingInspection` |
| RedundantTypeArguments | 3 · 35 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.miscGenerics.RedundantTypeArgsInspection` |
| DataFlowIssue | 13 · 18 · 0 · 2 · 1 · 1 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.dataFlow.DataFlowInspection` |
| NullableProblems | 0 · 19 · 0 · 0 · 0 · 11 | 本地 | JAVA | WARNING | D10 / A2 | `com.intellij.codeInspection.nullable.NullableStuffInspection` |
| RawUseOfParameterizedType | 0 · 6 · 2 · 17 · 0 · 1 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.miscGenerics.RawUseOfParameterizedTypeInspection` |
| RedundantCast | 18 · 5 · 1 · 1 · 1 · 0 | 本地 | JAVA | WARNING | D10 / A1 | `com.intellij.codeInspection.redundantCast.RedundantCastInspection` |
| FinalMethodInFinalClass | 25 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.classlayout.FinalMethodInFinalClassInspection` |
| JavadocReference | 2 · 6 · 16 · 0 · 1 · 0 | 本地 | JAVA | ERROR | D10 / A2 | `com.intellij.codeInspection.javaDoc.JavaDocReferenceInspection` |
| UnusedReturnValue | 13 · 0 · 7 · 5 · 0 · 0 | 全局 | JAVA | WARNING | D8 / A3 | `com.intellij.codeInspection.unusedReturnValue.UnusedReturnValue` |
| FinalStaticMethod | 9 · 0 · 15 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.classlayout.FinalStaticMethodInspection` |
| MagicConstant | 0 · 1 · 17 · 4 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A2 | `com.intellij.codeInspection.magicConstant.MagicConstantInspection` |
| RedundantSuppression | 13 · 4 · 4 · 0 · 0 · 0 | 全局 | 空 | WARNING | D2 / A4 | `com.intellij.codeInspection.RedundantSuppressInspection` |
| SuspiciousMethodCalls | 0 · 20 · 1 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A1 | `com.intellij.codeInspection.miscGenerics.SuspiciousCollectionsMethodCallsInspection` |
| ClassEscapesItsScope | 12 · 0 · 3 · 5 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.visibility.ClassEscapesItsScopeInspection` |
| FinalPrivateMethod | 15 · 3 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.classlayout.FinalPrivateMethodInspection` |
| SuspiciousSystemArraycopy | 0 · 0 · 18 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bugs.SuspiciousSystemArraycopyInspection` |
| UNCHECKED_WARNING | 0 · 8 · 4 · 6 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.uncheckedWarnings.UncheckedWarningLocalInspection` |
| RedundantThrows | 4 · 0 · 0 · 12 · 0 · 1 | 全局 | JAVA | WARNING | D8 / A1 | `com.intellij.codeInspection.unneededThrows.RedundantThrowsDeclarationInspection` |
| CommentedOutCode | 14 · 0 · 2 · 0 · 0 · 0 | 本地 | JAVA | WEAK WARNING | D9 / A3 | `com.siyeh.ig.maturity.CommentedOutCodeInspection` |
| SpringMVCViewInspection | 0 · 0 · 0 · 0 · 16 · 0 | 本地 | UAST | WARNING | D14 / A11 | `com.intellij.spring.mvc.views.SpringMVCViewInspection` |
| SizeReplaceableByIsEmpty | 3 · 2 · 0 · 4 · 6 · 0 | 本地 | JAVA | WARNING | D9 / A3 | `com.siyeh.ig.style.SizeReplaceableByIsEmptyInspection` |
| SpringAutowiredFieldsWarningInspection | 0 · 0 · 0 · 0 · 14 · 0 | 本地 | UAST | WEAK WARNING | D6 / A10 | `com.intellij.spring.core.analysis.jvm.highlighting.SpringAutowiredFieldsWarningInspection` |
| UnusedAssignment | 8 · 2 · 1 · 0 · 3 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.defUse.DefUseInspection` |
| JpaDataSourceORMInspection | 0 · 0 · 0 · 0 · 0 · 13 | 本地 | UAST | WARNING | D5 / A7 | `com.intellij.jpa.highlighting.JpaDataSourceORMInspection` |
| MVCPathVariableInspection | 0 · 0 · 0 · 0 · 11 · 2 | 本地 | UAST | WARNING | D14 / A11 | `com.intellij.spring.mvc.pathVariables.MVCPathVariableInspection` |
| StaticInitializerReferencesSubClass | 0 · 2 · 11 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.threading.StaticInitializerReferencesSubClassInspection` |
| UnnecessaryLocalVariable | 4 · 0 · 1 · 0 · 7 · 1 | 本地 | JAVA | WARNING | D9 / A2 | `com.siyeh.ig.dataflow.UnnecessaryLocalVariableInspection` |
| PointlessArithmeticExpression | 0 · 11 · 0 · 0 · 1 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.numeric.PointlessArithmeticExpressionInspection` |
| SuspiciousNameCombination | 0 · 11 · 1 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.suspiciousNameCombination.SuspiciousNameCombinationInspection` |
| FieldMayBeFinal | 0 · 0 · 1 · 2 · 8 · 0 | 本地 | JAVA | WARNING | D9 / A3 | `com.siyeh.ig.style.FieldMayBeFinalInspection` |
| ForCanBeForeach | 6 · 3 · 0 · 0 · 2 · 0 | 本地 | JAVA | WARNING | D9 / A3 | `com.siyeh.ig.migration.ForCanBeForeachInspection` |
| MarkedForRemoval | 5 · 0 · 0 · 6 · 0 · 0 | 本地 | UAST | ERROR | D10 / A1 | `com.intellij.codeInspection.deprecation.MarkedForRemovalInspection` |
| SafeVarargsDetector | 0 · 9 · 2 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A1 | `com.intellij.codeInspection.PossibleHeapPollutionVarargsInspection` |
| BooleanMethodIsAlwaysInverted | 3 · 1 · 5 · 0 · 0 · 1 | 全局 | JAVA | WARNING | D9 / A2 | `com.intellij.codeInspection.booleanIsAlwaysInverted.BooleanMethodIsAlwaysInvertedInspection` |
| SameParameterValue | 5 · 3 · 2 · 0 · 0 · 0 | 全局 | UAST | WARNING | D8 / A2 | `com.intellij.codeInspection.sameParameterValue.SameParameterValueInspection` |
| SqlSourceToSinkFlow | 0 · 0 · 0 · 10 · 0 · 0 | 本地 | UAST | WARNING | D12 / A8 | `com.intellij.persistence.intelliLang.analysis.inspections.taint.SqlSourceToSinkFlowInspection` |
| ThrowableNotThrown | 9 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bugs.ThrowableNotThrownInspection` |
| EqualsWhichDoesntCheckParameterClass | 4 · 3 · 0 · 1 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bugs.EqualsWhichDoesntCheckParameterClassInspection` |
| OptionalUsedAsFieldOrParameterType | 0 · 8 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.abstraction.OptionalUsedAsFieldOrParameterTypeInspection` |
| UnnecessaryLabelOnContinueStatement | 8 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.controlflow.UnnecessaryLabelOnContinueStatementInspection` |
| Deprecation | 1 · 6 · 0 · 0 · 0 · 0 | 本地 | UAST | WARNING | D10 / A1 | `com.intellij.codeInspection.deprecation.DeprecationInspection` |
| EnhancedSwitchMigration | 6 · 0 · 0 · 0 · 1 · 0 | 本地 | JAVA | WARNING | D10 / A2 | `com.intellij.codeInspection.EnhancedSwitchMigrationInspection` |
| IgnoreResultOfCall | 3 · 0 · 2 · 2 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A3 | `com.siyeh.ig.bugs.IgnoreResultOfCallInspection` |
| RedundantMethodOverride | 6 · 0 · 1 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.inheritance.RedundantMethodOverrideInspection` |
| UnnecessaryToStringCall | 1 · 1 · 4 · 1 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.style.UnnecessaryToStringCallInspection` |
| PointlessBitwiseExpression | 0 · 5 · 1 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bitwise.PointlessBitwiseExpressionInspection` |
| StringConcatenationInsideStringBufferAppend | 1 · 0 · 0 · 0 · 5 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.performance.StringConcatenationInsideStringBufferAppendInspection` |
| StringEquality | 0 · 0 · 6 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bugs.StringEqualityInspection` |
| ClassCanBeRecord | 5 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WEAK WARNING | D10 / A3 | `com.intellij.codeInspection.classCanBeRecord.ClassCanBeRecordInspection` |
| EmptyStatementBody | 3 · 1 · 0 · 1 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A2 | `com.siyeh.ig.bugs.EmptyStatementBodyInspection` |
| ExtractMethodRecommender | 2 · 1 · 2 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A9 | `com.intellij.refactoring.extractMethod.ExtractMethodRecommenderInspection` |
| JavaPrintToLogpoint | 0 · 0 · 0 · 0 · 0 · 5 | 本地 | JAVA | DEBUGGER_SUGGESTION | D7 / A5 | `com.intellij.debugger.logpoints.java.inspection.JavaPrintToLogpointInspection` |
| JavadocLinkAsPlainText | 0 · 1 · 1 · 0 · 0 · 3 | 本地 | JAVA | WARNING | D10 / A2 | `com.intellij.codeInspection.javaDoc.JavadocLinkAsPlainTextInspection` |
| StringBufferReplaceableByString | 1 · 0 · 0 · 3 · 1 · 0 | 本地 | JAVA | WARNING | D9 / A3 | `com.siyeh.ig.style.StringBufferReplaceableByStringInspection` |
| TrivialIf | 2 · 1 · 0 · 0 · 2 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.controlflow.TrivialIfInspection` |
| WrapperTypeMayBePrimitive | 0 · 0 · 0 · 0 · 5 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.WrapperTypeMayBePrimitiveInspection` |
| DanglingJavadoc | 3 · 0 · 1 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.javadoc.DanglingJavadocInspection` |
| MissingSerialAnnotation | 0 · 0 · 0 · 0 · 4 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.serialization.MissingSerialAnnotationInspection` |
| NegativeIntConstantInLongContext | 0 · 3 · 1 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bitwise.NegativeIntConstantInLongContextInspection` |
| RedundantCompareCall | 0 · 0 · 4 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A2 | `com.intellij.codeInspection.RedundantCompareCallInspection` |
| WhileCanBeDoWhile | 4 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WEAK WARNING | D9 / A3 | `com.siyeh.ig.whileloop.WhileCanBeDoWhileInspection` |
| DuplicateExpressions | 0 · 3 · 0 · 0 · 0 · 0 | 本地 | JAVA | WEAK WARNING | D10 / A2 | `com.intellij.codeInspection.duplicateExpressions.DuplicateExpressionsInspection` |
| UnnecessarySemicolon | 1 · 2 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.style.UnnecessarySemicolonInspection` |
| CodeBlock2Expr | 0 · 0 · 0 · 0 · 0 · 2 | 本地 | JAVA | WARNING | D10 / A1 | `com.intellij.codeInspection.RedundantLambdaCodeBlockInspection` |
| ComparatorMethodParameterNotUsed | 0 · 2 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bugs.SuspiciousComparatorCompareInspection` |
| Convert2Lambda | 1 · 1 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A1 | `com.intellij.codeInspection.AnonymousCanBeLambdaInspection` |
| Convert2MethodRef | 0 · 0 · 1 · 0 · 0 · 1 | 本地 | JAVA | WARNING | D10 / A2 | `com.intellij.codeInspection.LambdaCanBeMethodReferenceInspection` |
| FieldCanBeLocal | 1 · 0 · 0 · 0 · 1 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.varScopeCanBeNarrowed.FieldCanBeLocalInspection` |
| ManualArrayToCollectionCopy | 2 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.performance.ManualArrayToCollectionCopyInspection` |
| PatternVariableCanBeUsed | 2 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A3 | `com.intellij.codeInspection.PatternVariableCanBeUsedInspection` |
| SortedCollectionWithNonComparableKeys | 0 · 2 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.siyeh.ig.bugs.SortedCollectionWithNonComparableKeysInspection` |
| TypeParameterExtendsObject | 1 · 0 · 0 · 1 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.style.TypeParameterExtendsObjectInspection` |
| UnnecessaryContinue | 2 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.controlflow.UnnecessaryContinueInspection` |
| Anonymous2MethodRef | 0 · 1 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A2 | `com.intellij.codeInspection.AnonymousCanBeMethodReferenceInspection` |
| AutoCloseableResource | 0 · 0 · 0 · 0 · 0 · 1 | 本地 | JAVA | WARNING | D9 / A3 | `com.siyeh.ig.resources.AutoCloseableResourceInspection` |
| DefaultAnnotationParam | 0 · 0 · 0 · 0 · 1 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.DefaultAnnotationParamInspection` |
| DuplicateBranchesInSwitch | 0 · 0 · 1 · 0 · 0 · 0 | 本地 | JAVA | WEAK WARNING | D10 / A3 | `com.intellij.codeInspection.DuplicateBranchesInSwitchInspection` |
| EqualsReplaceableByObjectsCall | 0 · 0 · 1 · 0 · 0 · 0 | 本地 | JAVA | WEAK WARNING | D9 / A1 | `com.siyeh.ig.migration.EqualsReplaceableByObjectsCallInspection` |
| EqualsWithItself | 0 · 1 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bugs.EqualsWithItselfInspection` |
| ExcessiveLambdaUsage | 0 · 0 · 0 · 1 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.lambdaToExplicit.ExcessiveLambdaUsageInspection` |
| HttpUrlsUsage | 0 · 0 · 0 · 0 · 1 · 0 | 本地 | 缺省 | WEAK WARNING | D13 / A6 | `com.intellij.httpClient.http.security.HttpUrlsUsageInspection` |
| JavaExistingMethodCanBeUsed | 0 · 1 · 0 · 0 · 0 · 0 | 本地 | JAVA | WEAK WARNING | D11 / A14 | `com.jetbrains.clones.languagescope.java.JavaExistingMethodCanBeUsedInspection` |
| NonFinalFieldInEnum | 0 · 0 · 0 · 0 · 1 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.classlayout.NonFinalFieldInEnumInspection` |
| NullArgumentToVariableArgMethod | 0 · 1 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bugs.NullArgumentToVariableArgMethodInspection` |
| NumberEquality | 0 · 0 · 1 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.bugs.NumberEqualityInspection` |
| OptionalGetWithoutIsPresent | 0 · 0 · 0 · 0 · 0 · 1 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.java18api.OptionalGetWithoutIsPresentInspection` |
| OptionalIsPresent | 0 · 1 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.OptionalIsPresentInspection` |
| RedundantClassCall | 1 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A3 | `com.siyeh.ig.redundancy.RedundantClassCallInspection` |
| RegExpRedundantEscape | 0 · 0 · 1 · 0 · 0 · 0 | 本地 | RegExp | WARNING | D3 / A15 | `org.intellij.lang.regexp.inspection.RegExpRedundantEscapeInspection` |
| RegExpUnnecessaryNonCapturingGroup | 0 · 0 · 0 · 0 · 1 · 0 | 本地 | RegExp | WARNING | D3 / A15 | `org.intellij.lang.regexp.inspection.UnnecessaryNonCapturingGroupInspection` |
| SerialVersionUIDNotStaticFinal | 0 · 0 · 1 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.serialization.SerialVersionUIDNotStaticFinalInspection` |
| SqlNoDataSourceInspection | 0 · 0 · 0 · 1 · 0 · 0 | 本地 | SQL | WARNING | D4 / A12 | `com.intellij.sql.inspections.configuration.SqlNoDataSourceInspection` |
| StringRepeatCanBeUsed | 0 · 0 · 0 · 1 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.StringRepeatCanBeUsedInspection` |
| ToArrayCallWithZeroLengthArrayArgument | 1 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A2 | `com.siyeh.ig.performance.ToArrayCallWithZeroLengthArrayArgumentInspection` |
| UnnecessaryReturn | 0 · 1 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D9 / A1 | `com.siyeh.ig.controlflow.UnnecessaryReturnInspection` |
| UseBulkOperation | 1 · 0 · 0 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A2 | `com.intellij.codeInspection.bulkOperation.UseBulkOperationInspection` |
| UseHashCodeMethodInspection | 0 · 0 · 1 · 0 · 0 · 0 | 本地 | JAVA | WARNING | D10 / A3 | `com.intellij.codeInspection.UseHashCodeMethodInspection` |

## 声明文件

| 编号 | 归档和路径 | XML SHA-256 |
|---|---|---|
| D1 | `lib/intellij.platform.duplicatesDetector.jar!/intellij.platform.duplicatesDetector.xml` | `928f3868d0ece07bdb2e49445f1d21dc05a9c9b9fdcf8bd80468a7585ff9fbbb` |
| D2 | `lib/intellij.platform.lang.impl.jar!/intellij.platform.lang.impl.xml` | `682d965497009bcd340eda60fb3f7f437d632feff849872f80c4131943ec33a3` |
| D3 | `lib/intellij.regexp.jar!/intellij.regexp.xml` | `4f0878ce8587ebf0c7c6f2cf433410da7a65446f3732acb2e6df00a2625c1aad` |
| D4 | `plugins/DatabaseTools/lib/modules/intellij.database.sql.impl.jar!/intellij.database.sql.impl.xml` | `788be930f0a1ed64f3deae5004979e36582fa8e683dfe7a73fa0393aa1c931cf` |
| D5 | `plugins/JPA/lib/jpa-support.jar!/META-INF/plugin.xml` | `2c7685c6b9bca6b1f699213baaf6549165b5abaa27bbef24e0e769e5957278bf` |
| D6 | `plugins/Spring/lib/modules/intellij.spring.core.analysis.jvm.jar!/intellij.spring.core.analysis.jvm.xml` | `853df4b35891443562bfe8ef7caa0d0b95dcbdd9394d34c86804fd3252ef678d` |
| D7 | `plugins/java/lib/modules/intellij.debugger.logpoints.java.jar!/intellij.debugger.logpoints.java.xml` | `1acc1cf43a5429647c31172c1fffc2f1f9ac0709c506a31173312b44f2fa0c80` |
| D8 | `plugins/java/lib/modules/intellij.java.backend.jar!/META-INF/GlobalInspections.xml` | `dea8f0e429a35d302ad9b5c06f3fa1fd10b80cf94a626352656ecfcc967851e5` |
| D9 | `plugins/java/lib/modules/intellij.java.backend.jar!/META-INF/InspectionGadgets.xml` | `4fe1db0ad55e2b2956ee658b67f857c221a31a16792454b7dca8e2585da4fd1a` |
| D10 | `plugins/java/lib/modules/intellij.java.backend.jar!/META-INF/Inspections.xml` | `ba9ef4ff0f50b343d99ffba300082ccf6b29bb6291692a093efdb07d1e14cb29` |
| D11 | `plugins/java/lib/modules/intellij.java.duplicatesDetection.jar!/intellij.java.duplicatesDetection.xml` | `ceeda9c30fec814a835180f0608b907482397a8710f7fa01f09bf9e288bf6af4` |
| D12 | `plugins/javaee-persistence-impl/lib/javaee-persistence-impl.jar!/intellij.javaee.persistence.impl.intelliLang.xml` | `9e9618b1b642f0ba9e049b87f3293bd02b60c4a6aea94b800534a49eaa5d40fd` |
| D13 | `plugins/restClient/lib/restClient.jar!/META-INF/plugin.xml` | `f6b0eeadcc5a673e2ebe10ff4874345f0b75a5da5db71dfb187f8f4ec02f9f0d` |
| D14 | `plugins/spring-mvc-plugin/lib/modules/intellij.spring.mvc.impl.jar!/intellij.spring.mvc.impl.xml` | `a667df7398361b521c90ea21259ff427c50773c1e66230567f3a574a5d76f0f9` |

## 实现归档

| 编号 | 文件 | SHA-256 |
|---|---|---|
| A1 | `plugins/java/lib/modules/intellij.java.analysis.impl.jar` | `fd11dec28f828e33ea8b3712977eb54b7bdb53a322d58a4a3c5ddca7649a1da1` |
| A2 | `plugins/java/lib/modules/intellij.java.impl.jar` | `decc532f5e71cc3887288992d6616415f6edb9c001658c6c69206e776ec78717` |
| A3 | `plugins/java/lib/modules/intellij.java.impl.inspections.jar` | `d0b43c839e01d3826bea8f92ce044a6eae1af986edc4773e0fbdb2e7a5087408` |
| A4 | `lib/intellij.platform.lang.impl.jar` | `8ee1686e0fbe0323e779a41ea48f62a9084ad7f7c5f755a9dc3ebfa472617d30` |
| A5 | `plugins/java/lib/modules/intellij.debugger.logpoints.java.jar` | `9743442b241193d070c7916dc19867bf1ba4125deff5bb53facde4a591d462b0` |
| A6 | `plugins/restClient/lib/restClient.jar` | `f0cbbd47f4b46b281d7798bb2a002a69573b4357d24231dc4ab827bfd565d57b` |
| A7 | `plugins/JPA/lib/jpa-support.jar` | `3da514e3d38a68ee8db5cc4c5a7b00949f83090c6490d165e5826d782f37a894` |
| A8 | `plugins/javaee-persistence-impl/lib/javaee-persistence-impl.jar` | `77862e34a012e3dd2f98f2e18cc1dfb2ebacd769265e906aab14065762d49ef5` |
| A9 | `plugins/java/lib/modules/intellij.java.impl.refactorings.jar` | `078ded107717626c38f2d0040ff08b5008cdd54a3d36962328ad32e5860132f6` |
| A10 | `plugins/Spring/lib/modules/intellij.spring.core.analysis.jvm.jar` | `de7a497b6e4f61a74c41f7c0b1b8acaca71bd7f20bee32a35ac359cd70508301` |
| A11 | `plugins/spring-mvc-plugin/lib/modules/intellij.spring.mvc.impl.jar` | `496813048753e0a2e153d413302995b7486abf5c57d4d1c72e910b2474a20df9` |
| A12 | `plugins/DatabaseTools/lib/modules/intellij.database.sql.impl.jar` | `ef26d56e4e9fe2f073a31b4d57ea27b6ca584e770d2acfb65be68d20ba648451` |
| A13 | `lib/intellij.platform.duplicatesDetector.jar` | `085cd4df0eb0bbb220ddf55691680e95525ac0f970ef6e708ef627b1525e89c1` |
| A14 | `plugins/java/lib/modules/intellij.java.duplicatesDetection.jar` | `ed2316ed1ba9a2f011985594e524f489afd7ef5601c5727945c0ca3b4582f6f1` |
| A15 | `lib/intellij.regexp.jar` | `f9b7a6b94912d7146c70b675372eec4096e5a6d6e15fd62cf984c63b7cb241b3` |
