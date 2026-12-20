# 旧检查器、合并名与抑制 ID

IU-263.8311.190。发行包静态 XML 的 `com.intellij.inspectionElementsMerger` 有 51 条声明，按实现类合为 48 个。ExplicitArrayFillingInspectionMerger、UnusedDeclarationInspectionMerger、Java8MapApiInspectionMerger 各有两条。同一类在不同配置文件出现不能推定运行时调用两次。

对每个实现的 class 对照 getMergedToolName、getSourceToolNames 和 getSuppressIds。表按目标名排列，旧键按返回数组顺序列出。横线为继承的空抑制列表。DuplicatesInspectionMerger 和 RedundantThrowsInspectionMerger 直接把旧键作为额外 ID。两个 unresolved reference 实现的数组来自类初始化器。四个命名实现委托实际检查对象，见表后。旧配置是否生成新配置还取决于[合并条件](profile-merge.md)。

| 合并后 | 旧键 | getSuppressIds | 实现类 |
|---|---|---|---|
| AssertBetweenInconvertibleTypes | AssertEqualsBetweenInconvertibleTypes、AssertEqualsBetweenInconvertibleTypesTestNG | — | AssertBetweenInconvertibleTypesMerger |
| AssignmentOrReturnOfFieldWithMutableType | AssignmentToCollectionFieldFromParameter、AssignmentToDateFieldFromParameter、ReturnOfCollectionField、ReturnOfDateField | AssignmentToCollectionOrArrayFieldFromParameter、AssignmentToDateFieldFromParameter、ReturnOfCollectionOrArrayField、ReturnOfDateField | AssignmentOrReturnOfFieldWithMutableTypeInspectionMerger |
| CallToSuspiciousStringMethod | StringEquals、StringEqualsIgnoreCase、StringCompareTo | CallToStringEquals、CallToStringEqualsIgnoreCase、CallToStringCompareTo | CallToSuspiciousStringMethodInspectionMerger |
| CatchMayIgnoreException | EmptyCatchBlock、UnusedCatchParameter | — | CatchMayIgnoreExceptionMerger |
| ConstantAssertArgument | ConstantJUnitAssertArgument、ConstantTestNGAssertArgument | — | ConstantAssertArgumentMerger |
| ConstantOnWrongSideOfComparison | ConstantOnLHSOfComparison、ConstantOnRHSOfComparison | ConstantOnLeftSideOfComparison、ConstantOnRightSideOfComparison | ConstantOnWrongSideOfComparisonInspectionMerger |
| ConstantValue | ConstantConditions | — | ConstantValueInspectionMerger |
| DataFlowIssue | ConstantConditions | — | DataFlowInspectionMerger |
| DuplicateCondition | DuplicateCondition、DuplicateBooleanBranch | — | DuplicateConditionInspectionMerger |
| DuplicatedCode | Duplicates | Duplicates | DuplicatesInspectionMerger |
| ExplicitArrayFilling | Java8ArraySetAll | — | ExplicitArrayFillingInspectionMerger |
| FieldNamingConvention | 见下表 field | — | FieldNamingConventionMerger |
| ForwardCompatibility | AssertAsName、EnumAsName | AssertAsIdentifier、EnumAsIdentifier | ForwardCompatibilityInspectionMerger |
| IncorrectFormatting | Reformat | — | IncorrectFormattingInspectionMerger |
| JSUnresolvedReference | JSUnresolvedVariable、JSUnresolvedFunction、ES6CheckImport | — | JSUnresolvedReferenceInspectionMerger |
| JUnitMalformedDeclaration | JUnitTestCaseWithNonTrivialConstructors、JUnitRule、JUnit5MalformedNestedClass、JUnit5MalformedExtensions、Junit5MalformedParameterized、BeforeOrAfterIsPublicVoidNoArg、BeforeClassOrAfterClassIsPublicStaticVoidNoArg、JUnit5MalformedRepeated、JUnitDatapoint、TestMethodIsPublicVoidNoArg、MalformedSetUpTearDown、TeardownIsPublicVoidNoArg、SetupIsPublicVoidNoArg | JUnitTestCaseWithNonTrivialConstructors、JUnitRule、JUnit5MalformedNestedClass、JUnit5MalformedExtensions、Junit5MalformedParameterized、BeforeOrAfterWithIncorrectSignature、BeforeOrAfterWithIncorrectSignature、JUnit5MalformedRepeated、JUnitDatapoint、TestMethodWithIncorrectSignature、MalformedSetUpTearDown、TearDownWithIncorrectSignature、SetUpWithIncorrectSignature | JUnitMalformedDeclarationInspectionMerger |
| JUnitMixedFramework | JUnit4AnnotatedMethodInJUnit3TestCase | JUnit4AnnotatedMethodInJUnit3TestCase | JUnitMixedFrameworkInspectionMerger |
| Java8MapApi | Java8CollectionsApi、Java8ReplaceMapGet | — | Java8MapApiInspectionMerger |
| JavadocDeclaration | JavaDoc | — | JavadocDeclarationMerger |
| LogStatementNotGuardedByLogCondition | LogStatementGuardedByLogCondition | — | LoggingStatementNotGuardedByLogConditionInspectionMerger |
| LoggingConditionDisagreesWithLogLevelStatement | LoggingConditionDisagreesWithLogStatement | — | LoggingConditionDisagreesWithLogLevelStatementInspectionMerger |
| LoggingPlaceholderCountMatchesArgumentCount | PlaceholderCountMatchesArgumentCount、KotlinPlaceholderCountMatchesArgumentCount | — | LoggingPlaceholderCountMatchesArgumentCountInspectionMerger |
| MethodOverridesInaccessibleMethodOfSuper | MethodOverridesPackageLocalMethod、MethodOverridesPrivateMethod | MethodOverridesPrivateMethodOfSuperclass、MethodOverridesPrivateMethodOfSuperclass | MethodOverridesInaccessibleMethodMerger |
| MisorderedAssertEqualsArguments | MisorderedAssertEqualsParameters、MisorderedAssertEqualsArgumentsTestNG | — | MisorderedAssertEqualsArgumentsMerger |
| MissingJavadoc | JavaDoc | — | MissingJavadocMerger |
| MisspelledMethodName | MethodNamesDifferOnlyByCase、MisspelledSetUp、MisspelledTearDown、MisspelledHashcode、MisspelledToString、MisspelledCompareTo | — | MisspelledMethodNameInspectionMerger |
| MultipleVariablesInDeclaration | MultipleDeclaration、MultipleTypedDeclaration | VariablesOfDifferentTypesInDeclaration、MultipleVariablesInDeclaration | MultipleVariablesInDeclarationInspectionMerger |
| NewClassNamingConvention | 见下表 class | — | ClassNamingConventionMerger |
| NewGroovyClassNamingConvention | 见下表 groovy | — | GroovyClassNamingConventionMerger |
| NewMethodNamingConvention | 见下表 method | — | MethodNamingConventionMerger |
| ObjectEquality | EqualityOperatorComparesObjects、ObjectEquality | — | ObjectEqualityInspectionMerger |
| OptionalOfNullableMisuse | DataFlowIssue、ConstantConditions | — | OptionalOfNullableMisuseInspectionMerger |
| PrivateMemberAccessBetweenOuterAndInnerClass | NonStaticInnerClassInSecureContext、PrivateMemberAccessBetweenOuterAndInnerClass | — | NonStaticInnerClassInSecureContextElementMerger |
| RedundantJavaTimeOperations | RedundantCreationJavaTime、RedundantCompareToJavaTime、RedundantExplicitChronoField | RedundantCreationJavaTime、RedundantCompareToJavaTime、RedundantExplicitChronoField | RedundantJavaTimeOperationMerger |
| RedundantThrows | RedundantThrowsDeclaration | RedundantThrowsDeclaration | RedundantThrowsInspectionMerger |
| RefusedBequest | RefusedBequest、CloneCallsSuperClone、SetupCallsSuperSetUp、TeardownCallsSuperTearDown、FinalizeCallsSuperFinalize | CloneDoesntCallSuperClone、SetUpDoesntCallSuperSetUp、TearDownDoesntCallSuperTearDown、FinalizeDoesntCallSuperFinalize | MethodDoesntCallSuperMethodInspectionMerger |
| SerializableDeserializableClassInSecureContext | DeserializableClassInSecureContext、SerializableClassInSecureContext | — | SerializableClassInSecureContextMerger |
| SimplifiableAssertion | SimplifiableJUnitAssertion、SimplifiedTestNGAssertion | — | SimplifiableAssertionMerger |
| SimplifiableConditionalExpression | SimplifiableConditionalExpression、UnnecessaryConditionalExpression | SimplifiableConditionalExpression、RedundantConditionalExpression | SimplifiableConditionalExpressionInspectionMerger |
| StringOperationCanBeSimplified | StringToString、SubstringZero、ConstantStringIntern、StringConstructor、RedundantStringOperation | StringToString、RedundantStringToString、SubstringZero、ConstantStringIntern、RedundantStringConstructorCall、StringConstructor、RedundantStringOperation | RedundantStringOperationMerger |
| TestInProductSource | TestCaseInProductCode、TestMethodInProductCode | JUnitTestCaseInProductSource、JUnitTestMethodInProductSource | TestInProductSourceInspectionMerger |
| ThrowableNotThrown | ThrowableInstanceNeverThrown、ThrowableResultOfMethodCallIgnored | — | ThrowableNeverThrownInspectionMerger |
| TypeScriptUnresolvedReference | TypeScriptUnresolvedVariable、TypeScriptUnresolvedFunction | — | TypeScriptUnresolvedReferenceInspectionMerger |
| UnnecessaryModifier | UnnecessaryEnumModifier、UnnecessaryInterfaceModifier、UnnecessaryRecordModifier | — | UnnecessaryModifierInspectionMerger |
| UrlHashCode | CollectionContainsUrl、EqualsHashCodeCalledOnUrl | CollectionContainsUrl、EqualsHashCodeCalledOnUrl | UrlHashCodeInspectionMerger |
| UseOfConcreteClass | LocalVariableOfConcreteClass、ParameterOfConcreteClass、MethodReturnOfConcreteClass、CastToConcreteClass、StaticVariableOfConcreteClass、InstanceVariableOfConcreteClass、InstanceofConcreteClass | LocalVariableOfConcreteClass、ParameterOfConcreteClass、MethodParameterOfConcreteClass、MethodReturnOfConcreteClass、CastToConcreteClass、StaticVariableOfConcreteClass、InstanceVariableOfConcreteClass、InstanceofConcreteClass、InstanceofInterfaces | UseOfConcreteClassMerger |
| WaitNotifyNotInSynchronizedContext | WaitNotInSynchronizedContext、NotifyNotInSynchronizedContext | WaitWhileNotSynced、NotifyNotInSynchronizedContext | WaitNotifyNotInSynchronizedContextInspectionMerger |
| unused | UNUSED_SYMBOL、UnusedDeclaration | — | UnusedDeclarationInspectionMerger |

## 命名规则怎样提供旧键

`AbstractNamingConventionMerger` 构造传入具体检查器。目标名由 getShortName 取得。这里各自直接 new 检查器，未设置 name provider 时 `InspectionProfileEntry.getShortName` 从简单类名先去尾部 Inspection 再去 InspectionBase。源数组从 getOldToolNames() 的集合生成。`AbstractNamingConventionInspection` 按 getExtensionList() 的迭代顺序逐个向 LinkedHashMap 注册 shortName，重复先 put 再记录错误，另存默认 bean 和默认禁用集合。旧键即命名规则表的 keySet，**包含默认关闭的规则**。扩展点监听器在新增时注册，移除时保留可写状态、删除 bean、规则和禁用标志。

下列是 naming.convention.class、method、field 三个扩展点的同版静态声明。每个 getShortName 返回值已和该行 XML 的 id 逐一对照。名称列有意保留真实返回值，特别是 JUnit。表按来源枚举，order 是扩展约束，不能把枚举先后写死为实际排序。

| 组 | 扩展类 | 旧键 | XML order |
|---|---|---|---|
| class | TypeParameterNamingConvention | TypeParameterNamingConvention | after JUnitTestClassNamingConvention |
| class | AnnotationNamingConvention | AnnotationNamingConvention | after TypeParameterNamingConvention |
| class | EnumeratedClassNamingConvention | EnumeratedClassNamingConvention | after AnnotationNamingConvention |
| class | InterfaceNamingConvention | InterfaceNamingConvention | after EnumeratedClassNamingConvention |
| class | AbstractClassNamingConvention | AbstractClassNamingConvention | after InterfaceNamingConvention |
| class | ClassNamingConvention | ClassNamingConvention | last |
| method | InstanceMethodNamingConvention | InstanceMethodNamingConvention | last |
| method | StaticMethodNamingConvention | StaticMethodNamingConvention | before InstanceMethodNamingConvention |
| method | NativeMethodNamingConvention | NativeMethodNamingConvention | before StaticMethodNamingConvention |
| field | EnumeratedConstantNamingConvention | EnumeratedConstantNamingConvention | first |
| field | ConstantWithMutableFieldTypeNamingConvention | ConstantWithMutableFieldTypeNamingConvention | after EnumeratedConstantNamingConvention |
| field | ConstantNamingConvention | ConstantNamingConvention | after ConstantWithMutableFieldTypeNamingConvention |
| field | StaticVariableNamingConvention | StaticVariableNamingConvention | after ConstantWithMutableFieldTypeNamingConvention |
| field | InstanceVariableNamingConvention | InstanceVariableNamingConvention | after StaticVariableNamingConvention |
| class | AbstractTestClassNamingConvention | JUnitAbstractTestClassNamingConvention | first |
| class | TestSuiteNamingConvention | TestSuiteNamingConvention | after JUnitAbstractTestClassNamingConvention |
| class | TestClassNamingConvention | JUnitTestClassNamingConvention | after TestSuiteNamingConvention |
| method | JUnit3MethodNamingConvention | JUnit3MethodNamingConvention | first |
| method | JUnit4MethodNamingConvention | JUnit4MethodNamingConvention | after JUnit3MethodNamingConvention |
| method | TestNGMethodNamingConvention | TestNGMethodNamingConvention | first |

* ClassNamingConventionMerger 使用 NewClassNamingConventionInspection，默认项 ClassNamingConvention。MethodNamingConventionMerger 使用 NewMethodNamingConventionInspection，默认项 InstanceMethodNamingConvention。FieldNamingConventionMerger 使用 FieldNamingConventionInspection，默认项 null，另有来源替换。
* GroovyClassNamingConventionMerger 使用 NewGroovyClassNamingConventionInspection，默认项 GroovyClassNamingConvention。它复用 class 扩展列表，注册和注销均包一层。`NewGroovyClassNamingConventionInspection$1.getShortName` 保留 JUnit 开头的键，其余加 Groovy 前缀。加前缀前若键以 Enum 开头，主体改用 EnumerationNamingConvention。因此 EnumeratedClassNamingConvention 变为 GroovyEnumerationNamingConvention，TestSuiteNamingConvention 变为 GroovyTestSuiteNamingConvention。

Rivo 的 `crates/inspect/src/profile.rs` 和 `crates/inspect/src/suppression.rs` 分别消费配置键和抑制名。合并方向、命名规则启用和实际报告工具 ID 是三个条件。此表只核对注册及取值，既不表明所有插件都处于启用状态，也不代表每个检查已经逆向完成。
