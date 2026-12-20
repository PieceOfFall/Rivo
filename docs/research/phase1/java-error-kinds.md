# Java 错误定义与产生位置

接[Java 访问器](java-dispatch.md)。按 IU-263.8311.190 `plugins/java/lib/modules/intellij.java.codeserver.highlighting.jar` 的 REA 归档清单定位。归档 SHA-256 为 `52d982b25f5bd72a3f8dd924da169ad4777cc58e5b3ca03e78fe4396db077d29`。下表是从同一归档的类文件交叉索引出的代码位置，未保存第三方字节码、实现文本或消息资源。

## 如何核对

1. 从 `com.intellij.java.codeserver.highlighting.errors.JavaErrorKinds` 的类初始化方法取每一个写入 `Simple` 或 `Parameterized` 静态字段的偏移。向前定位构造函数、初始资源键、依次应用的设置。每个定义对应一个初始化写入，字段类型以写入描述符为准。266 次从 `error` 创建，另 208 次从 `parameterized` 创建，其中前者有 17 次再转为带上下文的定义。最终 249 个 Simple、225 个 Parameterized。
2. 在同包上一级的 `JavaErrorVisitor`、17 个 checker 和它们的 7 个内部类中按同一字段的静态读取交叉查找。逐个核对这些 class 与归档清单中的 SHA-256。25 个类中共 539 处读取，指向 474 个定义，全部有来源。15 个定义由多个外层类读取。字段读取还可能参与判断或选择，计数不能推导出实际发出多少诊断。
3. 表中定义后的数字为 `JavaErrorKinds.<clinit>` 内的字节偏移。第二列默认使用本节的类名，引用其他类或内部类时写全短类名，偏移相对于具体方法。相同定义只列一行。按访问器、检查字段的声明次序，再按内部类归入首个读取者，不代表执行优先级。匹配任一字段可直接找到其余读取处。
4. `JavaCompilationError` 保留 kind、psi、context，按需委托给 kind 计算范围、跳转、类型、描述、提示。`psiForKind` 和 `forKind` 按定义对象的相等性选择，不能用显示文本替代。`JavaErrorKind` 默认范围为整个 PSI，跳转为零，类型为 ERROR，提示为空，描述由 `JavaCompilationErrorBundle` 按资源键取得。

## 读覆盖项

* **锚点**表示 `withAnchor`，取指定 PSI 节点的绝对范围，共 94 处。**相对范围**表示 `withRange`，返回空值时回退到原元素范围，其他结果右移原元素起点，共 63 处。**绝对范围**指初始化时直接传 `withAbsoluteRange` 的一处。三者都会设置范围函数，重复设置会抛异常。
* 唯一直接设置绝对范围的 `TYPE_INCOMPATIBLE` 在 3984 安装函数，4003 保存定义。父节点是赋值表达式时选择整个赋值。其他情况先取 `JavaErrorFormatUtil.getRange` 再右移 PSI 起点。该函数对成员取声明范围，对模块取模块范围，对 new 取类引用，对方法调用取方法引用名，对普通非方法引用取名称节点。未匹配时若紧邻下一兄弟为分号，就将末端增加一个字符。描述和提示由不兼容类型上下文分别计算。
* **描述**有 222 处覆盖，**提示**有 4 处，**类型**有 23 处，**跳转**有 6 处。带参数表示附带上下文，不能从是否带参数推出是否有自定义描述。初始资源键去重后为 471 个。`CLASS_DUPLICATE` 与 `CLASS_DUPLICATE_IN_OTHER_FILE` 同键，两种未处理异常同键，`TYPE_PARAMETER_DUPLICATE` 与 `TYPE_PARAMETER_ON_ANNOTATION_MEMBER` 也同键。重复类型参数的描述函数又改用 `type.parameter.duplicate`。按初始化键合并会丢失控制流和位置。
* `76d1a4b` 的 `crates/inspect/src/source.rs` 含 `expression_anchor`、`mismatch`、`assignment` 和 `check_tree`，`lib.rs` 中 `Collector::add_from` 汇合结果。当前表记录的是原实现中应回看的计算位置，不能把定义表直接转换为 Rust 消息常量。即便初始键和读取位置都能确定，仍须逐项核对触发条件、上下文和实际返回分支。

## 索引

| 首个索引归属 | 归入本节的定义 | 该类读取的不同定义 | 字段读取处 |
|---|---:|---:|---:|
| [JavaErrorVisitor](#javaerrorvisitor) | 16 | 16 | 16 |
| [AnnotationChecker](#annotationchecker) | 39 | 40 | 41 |
| [ClassChecker](#classchecker) | 56 | 56 | 61 |
| [RecordChecker](#recordchecker) | 14 | 14 | 14 |
| [ImportChecker](#importchecker) | 9 | 10 | 11 |
| [GenericsChecker](#genericschecker) | 45 | 45 | 50 |
| [TypeChecker](#typechecker) | 10 | 10 | 11 |
| [MethodChecker](#methodchecker) | 25 | 27 | 28 |
| [ReceiverChecker](#receiverchecker) | 5 | 5 | 5 |
| [ControlFlowChecker](#controlflowchecker) | 17 | 17 | 17 |
| [FunctionChecker](#functionchecker) | 23 | 29 | 33 |
| [PatternChecker](#patternchecker) | 12 | 13 | 14 |
| [ModuleChecker](#modulechecker) | 39 | 41 | 43 |
| [ModifierChecker](#modifierchecker) | 8 | 9 | 9 |
| [ExpressionChecker](#expressionchecker) | 78 | 85 | 91 |
| [SwitchChecker](#switchchecker) | 37 | 39 | 45 |
| [StatementChecker](#statementchecker) | 25 | 25 | 26 |
| [LiteralChecker](#literalchecker) | 16 | 17 | 24 |

## JavaErrorVisitor

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `UNSUPPORTED_FEATURE` 43 | `checkFeature` 27、`PatternChecker.checkDeconstructionErrors` 254、`SwitchChecker.checkLabelAndSelectorCompatibilityPattern` 429、`LiteralChecker.checkTextBlockEscapes` 43 | `insufficient.language.level` | 带参数、描述、相对范围 |
| `ILLEGAL_UNICODE_ESCAPE` 65 | `lambda$checkIllegalUnicodeEscapes$0` 1 | `illegal.unicode.escape` | 带参数、相对范围 |
| `ILLEGAL_CHARACTER` 87 | `checkUnicodeBadCharacter` 42 | `illegal.character` | 带参数、描述 |
| `SYNTAX_ERROR` 115 | `visitErrorElement` 22 | `syntax.error` | 相对范围、描述 |
| `PREVIEW_API_USAGE` 137 | `checkPreviewFeature` 49 | `preview.api.usage` | 带参数、描述 |
| `LAMBDA_NOT_FUNCTIONAL_INTERFACE` 547 | `visitMethodReferenceExpression` 539、`AnnotationChecker.checkFunctionalInterface` 136、`FunctionChecker.getFunctionalInterfaceError` 624 | `lambda.not.a.functional.interface` | 带参数、描述 |
| `LAMBDA_NOT_EXPECTED` 596 | `visitLambdaExpression` 50 | `lambda.not.expected` | 默认 |
| `LAMBDA_TYPE_INFERENCE_FAILURE` 623 | `visitLambdaExpression` 148 | `lambda.type.inference.failure` | 默认 |
| `METHOD_REFERENCE_NOT_EXPECTED` 757 | `visitMethodReferenceExpression` 150 | `method.reference.not.expected` | 默认 |
| `ENUM_CONSTANT_MODIFIER` 2787 | `visitKeyword` 166 | `enum.constant.modifier` | 默认 |
| `METHOD_THROWS_CLASS_NAME_EXPECTED` 3230 | `checkElementInReferenceList` 322 | `method.throws.class.name.expected` | 默认 |
| `TYPE_INCOMPATIBLE` 4003 | `reportIncompatibleType` 35、`FunctionChecker.checkLambdaInferenceFailure` 128、`ExpressionChecker.checkIncompatibleType` 128 | `type.incompatible` | 带参数、绝对范围、描述、提示 |
| `REFERENCE_UNRESOLVED` 6120 | `doVisitReferenceElement` 225、`ImportChecker.checkImportStaticReferenceElement` 102、`ModuleChecker.checkServiceReference` 30、`ExpressionChecker.checkUnresolvedReference` 449 | `reference.unresolved` | 类型、描述、锚点 |
| `COMMENT_SHEBANG_JAVA_FILE` 6422 | `checkShebangComment` 57 | `comment.shebang.java.file` | 相对范围 |
| `COMMENT_UNCLOSED` 6442 | `checkUnclosedComment` 57 | `comment.unclosed` | 相对范围 |
| `STRING_TEMPLATE_VOID_NOT_ALLOWED_IN_EMBEDDED` 7240 | `visitTemplate` 77 | `string.template.void.not.allowed.in.embedded` | 默认 |

## AnnotationChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `ANNOTATION_NOT_ALLOWED_HERE` 146 | `checkAnnotationApplicability` 61 | `annotation.not.allowed.here` | 默认 |
| `ANNOTATION_NOT_ALLOWED_ON_PACKAGE` 175 | `checkPackageAnnotationContainingFile` 43 | `annotation.not.allowed.on.package` | 锚点 |
| `ANNOTATION_MEMBER_THROWS_NOT_ALLOWED` 195 | `checkAnnotationDeclaration` 36 | `annotation.member.may.not.have.throws.list` | 锚点 |
| `ANNOTATION_MEMBER_MAY_NOT_HAVE_PARAMETERS` 207 | `checkAnnotationMethodParameters` 45 | `annotation.member.may.not.have.parameters` | 默认 |
| `ANNOTATION_NOT_ALLOWED_EXTENDS` 227 | `checkAnnotationDeclaration` 93 | `annotation.may.not.have.extends.list` | 锚点 |
| `ANNOTATION_NOT_ALLOWED_VAR` 245 | `checkAnnotationApplicability` 416 | `annotation.not.allowed.var` | 默认 |
| `ANNOTATION_NOT_ALLOWED_VOID` 254 | `checkAnnotationApplicability` 391 | `annotation.not.allowed.void` | 默认 |
| `ANNOTATION_NOT_ALLOWED_CLASS` 263 | `checkAnnotationApplicability` 252 | `annotation.not.allowed.class` | 默认 |
| `ANNOTATION_NOT_ALLOWED_REF` 272 | `checkReferenceTarget` 36 | `annotation.not.allowed.ref` | 默认 |
| `ANNOTATION_NOT_ALLOWED_STATIC` 281 | `checkReferenceTarget` 58 | `annotation.not.allowed.static` | 默认 |
| `ANNOTATION_TYPE_EXPECTED` 290 | `checkAnnotationType` 58 | `annotation.type.expected` | 默认 |
| `ANNOTATION_REPEATED_TARGET` 299 | `checkTargetAnnotationDuplicates` 198 | `annotation.repeated.target` | 默认 |
| `ANNOTATION_ATTRIBUTE_NAME_MISSING` 308 | `checkNameValuePair` 74 | `annotation.attribute.name.missing` | 默认 |
| `ANNOTATION_ATTRIBUTE_NON_CLASS_LITERAL` 317 | `checkMemberValueType` 79 | `annotation.attribute.non.class.literal` | 默认 |
| `ANNOTATION_ATTRIBUTE_NON_ENUM_CONSTANT` 326 | `checkMemberValueType` 373 | `annotation.attribute.non.enum.constant` | 默认 |
| `ANNOTATION_ATTRIBUTE_NON_CONSTANT` 335 | `checkConstantExpression` 65 | `annotation.attribute.non.constant` | 默认 |
| `ANNOTATION_CYCLIC_TYPE` 344 | `checkCyclicMemberType` 48 | `annotation.cyclic.element.type` | 默认 |
| `ANNOTATION_MEMBER_CLASH` 374 | `checkClashesWithSuperMethods` 99 | `annotation.member.clash` | 带参数、锚点、描述 |
| `ANNOTATION_METHOD_INVALID_TYPE` 397 | `checkValidAnnotationType` 23 | `annotation.member.invalid.type` | 带参数、描述 |
| `ANNOTATION_ATTRIBUTE_INCOMPATIBLE_TYPE` 420 | `checkMemberValueType` 228, 430 | `annotation.attribute.incompatible.type` | 带参数、描述 |
| `ANNOTATION_ATTRIBUTE_ILLEGAL_ARRAY_INITIALIZER` 443 | `checkMemberValueType` 271 | `annotation.attribute.illegal.array.initializer` | 带参数、描述 |
| `ANNOTATION_ATTRIBUTE_DUPLICATE` 466 | `checkDuplicateAttribute` 87 | `annotation.attribute.duplicate` | 带参数、描述 |
| `ANNOTATION_ATTRIBUTE_UNKNOWN_METHOD` 505 | `checkNameValuePair` 147 | `annotation.attribute.unknown.method` | 带参数、锚点、类型、描述 |
| `LAMBDA_NO_TARGET_METHOD` 556 | `checkFunctionalInterface` 155、`FunctionChecker.getFunctionalInterfaceError` 175, 443, 585 | `lambda.no.target.method.found` | 带参数 |
| `LAMBDA_MULTIPLE_TARGET_METHODS` 578 | `checkFunctionalInterface` 174、`FunctionChecker.getFunctionalInterfaceError` 278, 328, 596 | `lambda.multiple.sam.candidates` | 带参数、描述 |
| `FUNCTIONAL_INTERFACE_SEALED` 587 | `checkFunctionalInterface` 203 | `lambda.sealed.functional.interface` | 带参数 |
| `ANNOTATION_NOT_APPLICABLE` 1030 | `checkAnnotationApplicability` 205 | `annotation.not.applicable` | 带参数、描述 |
| `ANNOTATION_MISSING_ATTRIBUTE` 1061 | `checkMissingAttributes` 254 | `annotation.missing.attribute` | 带参数、锚点、描述 |
| `ANNOTATION_CONTAINER_WRONG_PLACE` 1081 | `checkDuplicateAnnotations` 75 | `annotation.container.wrong.place` | 描述 |
| `ANNOTATION_CONTAINER_NOT_APPLICABLE` 1103 | `checkDuplicateAnnotations` 226 | `annotation.container.not.applicable` | 带参数、描述 |
| `ANNOTATION_DUPLICATE` 1123 | `checkDuplicateAnnotations` 116 | `annotation.duplicate` | 锚点 |
| `ANNOTATION_DUPLICATE_NON_REPEATABLE` 1151 | `checkDuplicateAnnotations` 150 | `annotation.duplicate.non.repeatable` | 锚点、描述 |
| `ANNOTATION_DUPLICATE_EXPLAINED` 1182 | `checkDuplicateAnnotations` 177 | `annotation.duplicate.explained` | 带参数、锚点、描述 |
| `ANNOTATION_MALFORMED_REPEATABLE_EXPLAINED` 1205 | `checkRepeatableAnnotation` 52 | `annotation.malformed.repeatable.explained` | 带参数、描述 |
| `SAFE_VARARGS_ON_RECORD_COMPONENT` 1214 | `checkSafeVarargAnnotation` 68 | `safe.varargs.on.record.component` | 默认 |
| `SAFE_VARARGS_ON_FIXED_ARITY` 1223 | `checkSafeVarargAnnotation` 110 | `safe.varargs.on.fixed.arity` | 带参数 |
| `SAFE_VARARGS_ON_NON_FINAL_METHOD` 1232 | `checkSafeVarargAnnotation` 137 | `safe.varargs.on.non.final.method` | 带参数 |
| `OVERRIDE_ON_STATIC_METHOD` 1241 | `checkOverrideAnnotation` 90 | `override.on.static.method` | 带参数 |
| `OVERRIDE_ON_NON_OVERRIDING_METHOD` 1250 | `checkOverrideAnnotation` 288 | `override.on.non-overriding.method` | 带参数 |

## ClassChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `ANNOTATION_NOT_ALLOWED_IN_PERMIT_LIST` 155 | `checkPermitsList` 279 | `annotation.not.allowed.in.permit.list` | 默认 |
| `ANNOTATION_LOCAL` 236 | `checkMustNotBeLocal` 122 | `annotation.cannot.be.local` | 默认 |
| `ANNOTATION_PERMITS` 525 | `checkPermitsList` 141 | `annotation.permits` | 锚点 |
| `CLASS_NO_ABSTRACT_METHOD` 1387 | `checkClassWithAbstractMethods` 39、`checkEnumWithAbstractMethods` 87、`MethodChecker.checkUnrelatedDefaultMethods` 98 | `class.must.implement.method` | 带参数、相对范围、描述 |
| `CLASS_ALREADY_IMPORTED` 1474 | `checkClassAlreadyImported` 164 | `class.already.imported` | 锚点、描述 |
| `CLASS_DUPLICATE` 1512 | `checkDuplicateNestedClass` 92, 291 | `class.duplicate` | 带参数、锚点、类型、描述 |
| `CLASS_DUPLICATE_IN_OTHER_FILE` 1550 | `checkDuplicateClasses` 147 | `class.duplicate` | 带参数、锚点、类型、描述 |
| `CLASS_CLASHES_WITH_PACKAGE` 1585 | `checkClassAndPackageConflict` 35, 158 | `class.clashes.with.package` | 锚点、类型、描述 |
| `CLASS_WRONG_FILE_NAME` 1631 | `checkPublicClassInRightFile` 97 | `class.wrong.filename` | 相对范围、描述 |
| `CLASS_CYCLIC_INHERITANCE` 1661 | `checkCyclicInheritance` 22 | `class.cyclic.inheritance` | 带参数、相对范围、描述 |
| `CLASS_REFERENCE_LIST_DUPLICATE` 1682 | `checkExtendsDuplicate` 138 | `class.reference.list.duplicate` | 带参数、描述 |
| `CLASS_REFERENCE_LIST_NAME_EXPECTED` 1691 | `checkClassExtendsForeignInnerClass` 142 | `class.reference.list.name.expected` | 默认 |
| `CLASS_REFERENCE_LIST_INNER_PRIVATE` 1712 | `ClassChecker$1.visitReferenceElement` 82 | `class.reference.list.inner.private` | 带参数、描述 |
| `CLASS_REFERENCE_LIST_NO_ENCLOSING_INSTANCE` 1733 | `ClassChecker$1.visitReferenceElement` 185 | `class.reference.list.no.enclosing.instance` | 带参数、描述 |
| `CLASS_CANNOT_EXTEND_MULTIPLE_CLASSES` 1742 | `checkClassExtendsOnlyOneClass` 68 | `class.cannot.extend.multiple.classes` | 默认 |
| `CLASS_EXTENDS_INTERFACE` 1751 | `checkExtendsClassAndImplementsInterface` 128 | `class.extends.interface` | 带参数 |
| `CLASS_EXTENDS_SEALED_LOCAL` 1760 | `checkExtendsSealedClass` 50 | `class.extends.sealed.local` | 带参数 |
| `CLASS_EXTENDS_SEALED_NOT_PERMITTED` 1782 | `checkExtendsSealedClass` 185 | `class.extends.sealed.not.permitted` | 带参数、描述 |
| `CLASS_EXTENDS_SEALED_ANOTHER_MODULE` 1796 | `checkPermitsList` 484 | `class.extends.sealed.another.module` | 带参数 |
| `CLASS_EXTENDS_SEALED_ANOTHER_PACKAGE` 1818 | `checkPermitsList` 438、`checkExtendsSealedClass` 90 | `class.extends.sealed.another.package` | 带参数、描述 |
| `CLASS_EXTENDS_PROHIBITED_CLASS` 1839 | `checkExtendsProhibitedClass` 79 | `class.extends.prohibited.class` | 带参数、描述 |
| `CLASS_EXTENDS_FINAL` 1869 | `checkCannotInheritFromFinal` 43 | `class.extends.final` | 带参数、描述 |
| `CLASS_ANONYMOUS_EXTENDS_SEALED` 1889 | `checkAnonymousSealedProhibited` 50 | `class.anonymous.extends.sealed` | 锚点 |
| `CLASS_IMPLEMENTS_CLASS` 1898 | `checkExtendsClassAndImplementsInterface` 120 | `class.implements.class` | 带参数 |
| `CLASS_SEALED_NO_INHERITORS` 1917 | `checkSealedClassInheritors` 89 | `class.sealed.no.inheritors` | 锚点 |
| `CLASS_SEALED_INCOMPLETE_PERMITS` 1936 | `checkSealedClassInheritors` 174 | `class.sealed.incomplete.permits` | 锚点 |
| `CLASS_SEALED_INHERITOR_EXPECTED_MODIFIERS_CAN_BE_FINAL` 1955 | `checkSealedSuper` 126 | `class.sealed.inheritor.expected.modifiers.can.be.final` | 锚点 |
| `CLASS_SEALED_INHERITOR_EXPECTED_MODIFIERS` 1974 | `checkSealedSuper` 132 | `class.sealed.inheritor.expected.modifiers` | 锚点 |
| `CLASS_SEALED_PERMITS_ON_NON_SEALED` 2001 | `checkPermitsList` 176 | `class.sealed.permits.on.non.sealed` | 锚点、描述 |
| `CLASS_PERMITTED_MUST_HAVE_MODIFIER` 2195 | `checkPermitsList` 528 | `class.permitted.must.have.modifier` | 带参数 |
| `CLASS_PERMITTED_NOT_DIRECT_SUBCLASS` 2217 | `checkPermitsList` 394 | `class.permitted.not.direct.subclass` | 带参数、描述 |
| `VALUE_CLASS_EXTENDS_NON_ABSTRACT` 2247 | `checkValueClassExtends` 64 | `value.class.extends.non.abstract` | 默认 |
| `INSTANTIATION_ENUM` 2256 | `checkIllegalInstantiation` 79 | `instantiation.enum` | 默认 |
| `INSTANTIATION_ABSTRACT` 2278 | `checkIllegalInstantiation` 55 | `instantiation.abstract` | 带参数、描述 |
| `RECORD_INSTANCE_INITIALIZER` 2336 | `checkIllegalInstanceMemberInRecord` 54 | `record.instance.initializer` | 默认 |
| `RECORD_INSTANCE_FIELD` 2345 | `checkIllegalInstanceMemberInRecord` 65 | `record.instance.field` | 默认 |
| `RECORD_EXTENDS` 2365 | `checkExtendsAllowed` 56 | `record.extends` | 锚点 |
| `RECORD_PERMITS` 2385 | `checkPermitsList` 133 | `record.permits` | 锚点 |
| `ENUM_EXTENDS` 2733 | `checkExtendsAllowed` 82 | `enum.extends` | 锚点 |
| `ENUM_PERMITS` 2753 | `checkPermitsList` 116 | `enum.permits` | 锚点 |
| `INTERFACE_CLASS_INITIALIZER` 2796 | `checkThingNotAllowedInInterface` 85 | `interface.class.initializer` | 默认 |
| `INTERFACE_CONSTRUCTOR` 2805 | `checkThingNotAllowedInInterface` 55 | `interface.constructor` | 默认 |
| `INTERFACE_IMPLEMENTS` 2825 | `checkImplementsAllowed` 58 | `interface.implements` | 锚点 |
| `INTERFACE_EXTENDS_CLASS` 2834 | `checkExtendsClassAndImplementsInterface` 107 | `interface.extends.class` | 带参数 |
| `CLASS_IMPLICIT_NO_MAIN_METHOD` 2855 | `checkImplicitClassWellFormed` 124 | `class.implicit.no.main.method` | 带参数、类型 |
| `CLASS_IMPLICIT_INVALID_FILE_NAME` 2876 | `checkImplicitClassWellFormed` 61 | `class.implicit.invalid.file.name` | 带参数、类型 |
| `CLASS_IMPLICIT_INITIALIZER` 2885 | `checkInitializersInImplicitClass` 38 | `class.implicit.initializer` | 默认 |
| `CLASS_IMPLICIT_PACKAGE` 2894 | `checkPackageNotAllowedInImplicitClass` 52 | `class.implicit.package.statement` | 默认 |
| `IDENTIFIER_RESTRICTED` 2914 | `checkClassRestrictedKeyword` 34 | `identifier.restricted` | 描述 |
| `CONSTRUCTOR_AMBIGUOUS_IMPLICIT_CALL` 3759 | `checkBaseClassDefaultConstructorProblem` 180 | `constructor.ambiguous.implicit.call` | 带参数、描述、相对范围 |
| `CONSTRUCTOR_NO_DEFAULT` 3789 | `checkBaseClassDefaultConstructorProblem` 243 | `constructor.no.default` | 带参数、描述、相对范围 |
| `EXCEPTION_UNHANDLED` 3844 | `checkDefaultConstructorThrowsException` 113、`MethodChecker.checkConstructorHandleSuperClassExceptions` 73、`ExpressionChecker.checkUnhandledExceptions` 56 | `exception.unhandled` | 带参数、相对范围、类型、描述 |
| `TYPE_ARGUMENT_IN_PERMITS_LIST` 4110 | `checkPermitsList` 322 | `type.argument.in.permits.list` | 默认 |
| `REFERENCE_MEMBER_BEFORE_CONSTRUCTOR` 5860 | `checkImplicitThisReferenceBeforeSuper` 95, 162、`ExpressionChecker.checkMemberReferencedBeforeConstructorCalled` 1285 | `reference.member.before.constructor` | 带参数、相对范围、描述 |
| `CALL_SUPER_ENUM_CONSTRUCTOR` 6752 | `checkEnumSuperConstructorCall` 84 | `call.super.enum.constructor` | 默认 |
| `CALL_SUPER_QUALIFIER_NOT_INNER_CLASS` 6774 | `checkSuperQualifierType` 150 | `call.super.qualifier.not.inner.class` | 带参数、描述 |

## RecordChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `RECORD_NO_HEADER` 2318 | `checkRecordHeader` 63 | `record.no.header` | 锚点 |
| `RECORD_HEADER_REGULAR_CLASS` 2327 | `checkRecordHeader` 32 | `record.header.regular.class` | 默认 |
| `RECORD_COMPONENT_VARARG_NOT_LAST` 2394 | `checkRecordComponentWellFormed` 30 | `record.component.vararg.not.last` | 默认 |
| `RECORD_COMPONENT_CSTYLE_DECLARATION` 2417 | `checkRecordComponentWellFormed` 54 | `record.component.cstyle.declaration` | 带参数、相对范围 |
| `RECORD_COMPONENT_RESTRICTED_NAME` 2445 | `checkRecordComponentWellFormed` 98 | `record.component.restricted.name` | 锚点、描述 |
| `RECORD_SPECIAL_METHOD_TYPE_PARAMETERS` 2493 | `checkRecordSpecialMethodDeclaration` 45 | `record.special.method.type.parameters` | 描述 |
| `RECORD_SPECIAL_METHOD_THROWS` 2521 | `checkRecordSpecialMethodDeclaration` 157 | `record.special.method.throws` | 锚点、描述 |
| `RECORD_CONSTRUCTOR_STRONGER_ACCESS` 2551 | `checkRecordSpecialMethodDeclaration` 121 | `record.constructor.stronger.access` | 带参数、锚点、描述 |
| `RECORD_ACCESSOR_WRONG_RETURN_TYPE` 2581 | `checkRecordAccessorDeclaration` 91 | `record.accessor.wrong.return.type` | 带参数、锚点、描述 |
| `RECORD_ACCESSOR_NON_PUBLIC` 2600 | `checkRecordAccessorDeclaration` 128 | `record.accessor.non.public` | 锚点 |
| `RECORD_NO_CONSTRUCTOR_CALL_IN_NON_CANONICAL` 2619 | `checkRecordConstructorDeclaration` 275 | `record.no.constructor.call.in.non.canonical` | 锚点 |
| `RECORD_CANONICAL_CONSTRUCTOR_WRONG_PARAMETER_TYPE` 2650 | `checkRecordConstructorDeclaration` 174 | `record.canonical.constructor.wrong.parameter.type` | 带参数、锚点、描述 |
| `RECORD_CANONICAL_CONSTRUCTOR_WRONG_PARAMETER_NAME` 2681 | `checkRecordConstructorDeclaration` 214 | `record.canonical.constructor.wrong.parameter.name` | 带参数、锚点、描述 |
| `METHOD_NO_PARAMETER_LIST` 3221 | `checkRecordConstructorDeclaration` 63 | `method.no.parameter.list` | 锚点 |

## ImportChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `REFERENCE_PENDING` 6087 | `checkImportStaticReferenceElement` 84、`FunctionChecker.checkMethodReferenceResolve` 243、`ModuleChecker.reportUnresolvedJavaModule` 90、`ExpressionChecker.checkUnresolvedReference` 423、`ExpressionChecker.checkAmbiguousMethodCallIdentifier` 321, 432 | `incomplete.project.state.pending.reference` | 类型 |
| `IMPORT_MODULE_NOT_ALLOWED` 7404 | `checkImportModuleInModuleInfo` 24 | `module.import.not.allowed` | 默认 |
| `IMPORT_SINGLE_CLASS_CONFLICT` 7425 | `checkImportStaticReferenceElement` 219、`checkSingleImportClassConflict` 114 | `import.single.class.conflict` | 带参数、描述 |
| `IMPORT_SINGLE_STATIC_CLASS_ALREADY_DEFINED` 7444 | `checkImportStaticReferenceElement` 257 | `import.single.static.class.already.defined` | 描述 |
| `IMPORT_SINGLE_STATIC_CLASS_AMBIGUOUS` 7463 | `checkImportStaticReferenceElement` 251 | `import.single.static.class.ambiguous` | 描述 |
| `IMPORT_SINGLE_STATIC_FIELD_ALREADY_DEFINED` 7482 | `checkImportStaticReferenceElement` 371 | `import.single.static.field.already.defined` | 描述 |
| `IMPORT_SINGLE_STATIC_FIELD_AMBIGUOUS` 7501 | `checkImportStaticReferenceElement` 365 | `import.single.static.field.ambiguous` | 描述 |
| `IMPORT_STATIC_ON_DEMAND_RESOLVES_TO_CLASS` 7528 | `checkStaticOnDemandImportResolvesToClass` 52 | `import.static.on.demand.resolves.to.class` | 锚点、描述 |
| `IMPORT_LIST_EXTRA_SEMICOLON` 7540 | `checkExtraSemicolonBetweenImportStatements` 42 | `import.list.extra.semicolon` | 默认 |

## GenericsChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `CLASS_INHERITS_TYPE_PARAMETER` 1848 | `checkCannotInheritFromTypeParameter` 19 | `class.inherits.type.parameter` | 带参数 |
| `CLASS_INHERITANCE_DIFFERENT_TYPE_ARGUMENTS` 2075 | `checkInterfaceMultipleInheritance` 276 | `class.inheritance.different.type.arguments` | 带参数、相对范围、描述 |
| `CLASS_INHERITANCE_RAW_AND_GENERIC` 2105 | `checkInterfaceMultipleInheritance` 295 | `class.inheritance.raw.and.generic` | 带参数、相对范围、描述 |
| `CLASS_INHERITANCE_METHOD_CLASH` 2135 | `checkUnrelatedConcrete` 395 | `class.inheritance.method.clash` | 带参数、锚点、描述 |
| `CLASS_GENERIC_EXTENDS_EXCEPTION` 2144 | `checkGenericCannotExtendException` 146, 249, 31 | `class.generic.extends.exception` | 默认 |
| `CLASS_NOT_ACCESSIBLE` 2173 | `checkTypeAccessible` 141、`checkMemberSignatureTypesAccessibility` 260、`FunctionChecker.checkFunctionalInterfaceTypeAccessible` 367 | `class.not.accessible` | 带参数、相对范围、描述 |
| `ENUM_CONSTANT_ILLEGAL_ACCESS_IN_CONSTRUCTOR` 2775 | `checkAccessStaticFieldFromEnumConstructor` 64 | `enum.constant.illegal.access.in.constructor` | 带参数、描述 |
| `TYPE_PARAMETER_EXTENDS_INTERFACE_EXPECTED` 2923 | `checkElementInTypeParameterExtendsList` 87 | `type.parameter.extends.interface.expected` | 带参数 |
| `TYPE_PARAMETER_CANNOT_BE_FOLLOWED_BY_OTHER_BOUNDS` 2932 | `checkElementInTypeParameterExtendsList` 136 | `type.parameter.cannot.be.followed.by.other.bounds` | 带参数 |
| `TYPE_PARAMETER_ON_ENUM` 2941 | `checkTypeParametersList` 52 | `type.parameter.on.enum` | 默认 |
| `TYPE_PARAMETER_ON_ANNOTATION` 2950 | `checkTypeParametersList` 112 | `type.parameter.on.annotation` | 默认 |
| `TYPE_PARAMETER_ON_ANNOTATION_MEMBER` 2959 | `checkTypeParametersList` 74 | `type.parameter.on.annotation.member` | 默认 |
| `TYPE_PARAMETER_DUPLICATE` 2979 | `checkTypeParametersList` 213 | `type.parameter.on.annotation.member` | 描述 |
| `TYPE_PARAMETER_INCOMPATIBLE_UPPER_BOUNDS` 3009 | `checkInferredIntersections` 95 | `type.parameter.incompatible.upper.bounds` | 带参数、相对范围、描述 |
| `TYPE_PARAMETER_TYPE_NOT_WITHIN_EXTEND_BOUND` 3078 | `checkTypeParameterWithinItsBound` 200 | `type.parameter.type.not.within.extend.bound` | 带参数、描述 |
| `TYPE_PARAMETER_TYPE_NOT_WITHIN_IMPLEMENT_BOUND` 3101 | `checkTypeParameterWithinItsBound` 206 | `type.parameter.type.not.within.implement.bound` | 带参数、描述 |
| `TYPE_PARAMETER_ABSENT_CLASS` 3123 | `checkReferenceTypeArgumentList` 408 | `type.parameter.absent.class` | 带参数、描述 |
| `TYPE_PARAMETER_ABSENT_METHOD` 3145 | `checkReferenceTypeArgumentList` 376 | `type.parameter.absent.method` | 带参数、描述 |
| `TYPE_PARAMETER_COUNT_MISMATCH` 3172 | `checkReferenceTypeArgumentList` 428 | `type.parameter.count.mismatch` | 带参数、跳转、描述 |
| `METHOD_DEFAULT_OVERRIDES_OBJECT_MEMBER` 3404 | `checkDefaultMethodOverridesMemberOfJavaLangObject` 64 | `method.default.overrides.object.member` | 锚点、描述 |
| `METHOD_GENERIC_CLASH` 3595 | `getSameErasureMessage` 27 | `method.generic.same.erasure` | 带参数、相对范围、描述 |
| `TYPE_ARGUMENT_PRIMITIVE` 4074 | `checkReferenceTypeUsedAsTypeArgument` 117 | `type.argument.primitive` | 默认 |
| `TYPE_ARGUMENT_NOT_ALLOWED` 4083 | `checkParametersAllowed` 48 | `type.argument.not.allowed` | 默认 |
| `TYPE_ARGUMENT_ON_RAW_TYPE` 4092 | `checkParametersOnRaw` 455 | `type.argument.on.raw.type` | 默认 |
| `TYPE_ARGUMENT_ON_RAW_METHOD` 4101 | `checkParametersOnRaw` 461 | `type.argument.on.raw.method` | 默认 |
| `TYPE_WILDCARD_NOT_EXPECTED` 4122 | `checkWildcardUsage` 165 | `type.wildcard.not.expected` | 默认 |
| `TYPE_WILDCARD_MAY_BE_USED_ONLY_AS_REFERENCE_PARAMETERS` 4134 | `checkWildcardUsage` 191 | `type.wildcard.may.be.used.only.as.reference.parameters` | 默认 |
| `TYPE_WILDCARD_CANNOT_BE_INSTANTIATED` 4154 | `checkWildcardUsage` 104 | `type.wildcard.cannot.be.instantiated` | 描述 |
| `CATCH_TYPE_PARAMETER` 4508 | `checkCatchParameterIsClass` 74 | `catch.type.parameter` | 默认 |
| `ARRAY_GENERIC` 4572 | `checkGenericArrayCreation` 165, 267, 283 | `array.generic` | 默认 |
| `ARRAY_EMPTY_DIAMOND` 4581 | `checkGenericArrayCreation` 132 | `array.empty.diamond` | 默认 |
| `ARRAY_TYPE_ARGUMENTS` 4590 | `checkGenericArrayCreation` 57 | `array.type.arguments` | 默认 |
| `INSTANCEOF_TYPE_PARAMETER` 4837 | `checkIllegalForInstanceOf` 25 | `instanceof.type.parameter` | 默认 |
| `INSTANCEOF_ILLEGAL_GENERIC_TYPE` 4846 | `checkIllegalForInstanceOf` 49 | `instanceof.illegal.generic.type` | 默认 |
| `INSTANCEOF_UNSAFE_CAST` 4869 | `checkUnsafeCastInInstanceOf` 34 | `instanceof.unsafe.cast` | 带参数、描述 |
| `EXPRESSION_CLASS_TYPE_PARAMETER` 5554 | `checkClassAccess` 34 | `expression.class.type.parameter` | 默认 |
| `EXPRESSION_CLASS_PARAMETERIZED_TYPE` 5563 | `checkClassAccess` 57 | `expression.class.parameterized.type` | 默认 |
| `NEW_EXPRESSION_DIAMOND_NOT_APPLICABLE` 5687 | `checkReferenceTypeArgumentList` 82 | `new.expression.diamond.not.applicable` | 默认 |
| `NEW_EXPRESSION_DIAMOND_NOT_ALLOWED` 5732 | `checkDiamondTypeNotAllowed` 47 | `new.expression.diamond.not.allowed` | 默认 |
| `NEW_EXPRESSION_DIAMOND_ANONYMOUS_INNER_NON_PRIVATE` 5741 | `checkReferenceTypeArgumentList` 232 | `new.expression.diamond.anonymous.inner.non.private` | 默认 |
| `NEW_EXPRESSION_DIAMOND_INFERENCE_FAILURE` 5773 | `checkReferenceTypeArgumentList` 169 | `new.expression.diamond.inference.failure` | 带参数、描述 |
| `NEW_EXPRESSION_TYPE_PARAMETER` 5830 | `checkTypeParameterInstantiation` 56 | `new.expression.type.parameter` | 带参数、描述 |
| `REFERENCE_TYPE_ARGUMENT_STATIC_CLASS` 5882 | `checkSelectStaticClassFromParameterizedType` 84 | `reference.type.argument.static.class` | 带参数、描述 |
| `REFERENCE_TYPE_NEEDS_TYPE_ARGUMENTS` 5901 | `checkRawOnParameterizedType` 113 | `reference.type.needs.type.arguments` | 描述 |
| `REFERENCE_OUTER_TYPE_PARAMETER_FROM_STATIC_CONTEXT` 6287 | `checkTypeParameterReference` 113 | `reference.outer.type.parameter.from.static.context` | 带参数、类型、描述 |

## TypeChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `TYPE_VOID_ILLEGAL` 4012 | `checkIllegalVoidType` 163 | `type.void.illegal` | 默认 |
| `TYPE_UNKNOWN_CLASS` 4062 | `checkIllegalType` 122 | `type.unknown.class` | 描述 |
| `LVTI_NO_INITIALIZER` 4221 | `checkVarTypeApplicability` 73 | `lvti.no.initializer` | 锚点 |
| `LVTI_COMPOUND` 4255 | `checkVarTypeApplicability` 70 | `lvti.compound` | 默认 |
| `LVTI_VOID` 4275 | `checkVarTypeApplicability` 215 | `lvti.void` | 锚点 |
| `LVTI_NULL` 4295 | `checkVarTypeApplicability` 188 | `lvti.null` | 锚点 |
| `LVTI_LAMBDA` 4315 | `checkVarTypeApplicability` 108 | `lvti.lambda` | 锚点 |
| `LVTI_METHOD_REFERENCE` 4335 | `checkVarTypeApplicability` 114 | `lvti.method.reference` | 锚点 |
| `LVTI_ARRAY` 4354 | `checkVarTypeApplicability` 145, 259 | `lvti.array` | 锚点 |
| `ARRAY_TOO_MANY_DIMENSIONS` 4599 | `checkArrayType` 55 | `array.too.many.dimensions` | 默认 |

## MethodChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `CLASS_INHERITS_ABSTRACT_AND_DEFAULT` 1417 | `checkUnrelatedDefaultMethods` 170 | `class.inherits.abstract.and.default` | 带参数、锚点、描述 |
| `CLASS_INHERITS_UNRELATED_DEFAULTS` 1447 | `checkUnrelatedDefaultMethods` 176 | `class.inherits.unrelated.defaults` | 带参数、锚点、描述 |
| `VARARG_NOT_LAST_PARAMETER` 2690 | `checkVarArgParameterWellFormed` 57 | `vararg.not.last.parameter` | 默认 |
| `VARARG_CSTYLE_DECLARATION` 2713 | `checkVarArgParameterWellFormed` 81 | `vararg.cstyle.array.declaration` | 带参数、相对范围 |
| `METHOD_DUPLICATE` 3202 | `checkDuplicateMethod` 181 | `method.duplicate` | 带参数、相对范围、描述 |
| `METHOD_INTERFACE_BODY` 3249 | `checkMethodCanHaveBody` 218 | `method.interface.body` | 相对范围 |
| `METHOD_ABSTRACT_BODY` 3268 | `checkMethodCanHaveBody` 268 | `method.abstract.body` | 相对范围 |
| `METHOD_ABSTRACT_IN_NON_ABSTRACT_CLASS` 3282 | `checkAbstractMethodInConcreteClass` 125 | `method.abstract.in.non.abstract.class` | 带参数 |
| `METHOD_NATIVE_BODY` 3301 | `checkMethodCanHaveBody` 296 | `method.native.body` | 相对范围 |
| `METHOD_STATIC_IN_INTERFACE_SHOULD_HAVE_BODY` 3320 | `checkMethodCanHaveBody` 141 | `method.static.in.interface.should.have.body` | 相对范围 |
| `METHOD_PRIVATE_IN_INTERFACE_SHOULD_HAVE_BODY` 3339 | `checkMethodCanHaveBody` 176 | `method.private.in.interface.should.have.body` | 相对范围 |
| `METHOD_DEFAULT_SHOULD_HAVE_BODY` 3358 | `checkMethodCanHaveBody` 101 | `method.default.should.have.body` | 相对范围 |
| `METHOD_DEFAULT_IN_CLASS` 3377 | `checkMethodCanHaveBody` 240 | `method.default.in.class` | 相对范围 |
| `METHOD_SHOULD_HAVE_BODY` 3423 | `checkMethodMustHaveBody` 117 | `method.should.have.body` | 相对范围 |
| `METHOD_SHOULD_HAVE_BODY_OR_ABSTRACT` 3442 | `checkMethodMustHaveBody` 107 | `method.should.have.body.or.abstract` | 相对范围 |
| `METHOD_STATIC_OVERRIDES_INSTANCE` 3473 | `checkStaticMethodOverride` 113、`checkOverrideEquivalentInheritedMethods` 312 | `method.static.overrides.instance` | 带参数、相对范围、描述 |
| `METHOD_INSTANCE_OVERRIDES_STATIC` 3504 | `checkStaticMethodOverride` 119 | `method.instance.overrides.static` | 带参数、相对范围、描述 |
| `METHOD_OVERRIDES_FINAL` 3533 | `checkSuperMethodIsFinal` 34 | `method.overrides.final` | 带参数、相对范围、描述 |
| `METHOD_INHERITANCE_WEAKER_PRIVILEGES` 3564 | `checkIsWeaker` 64 | `method.inheritance.weaker.privileges` | 带参数、相对范围、描述 |
| `METHOD_INHERITANCE_CLASH_UNRELATED_RETURN_TYPES` 3625 | `lambda$checkInterfaceInheritedMethodsReturnTypes$0` 80 | `method.inheritance.clash.unrelated.return.types` | 带参数、相对范围、描述 |
| `METHOD_INHERITANCE_CLASH_INCOMPATIBLE_RETURN_TYPES` 3656 | `getSuperMethodSignatureError` 288 | `method.inheritance.clash.incompatible.return.types` | 带参数、相对范围、描述 |
| `METHOD_INHERITANCE_CLASH_DOES_NOT_THROW` 3687 | `checkMethodIncompatibleThrows` 329 | `method.inheritance.clash.does.not.throw` | 带参数、相对范围、描述 |
| `METHOD_MISSING_RETURN_TYPE` 3709 | `checkConstructorName` 73 | `method.missing.return.type` | 带参数、锚点 |
| `METHOD_MISSING_RETURN_TYPE_NOT_CONSTRUCTOR` 3728 | `checkConstructorName` 56 | `method.missing.return.type.not.constructor` | 锚点 |
| `CONSTRUCTOR_IN_IMPLICIT_CLASS` 3808 | `checkConstructorInImplicitClass` 35 | `constructor.in.implicit.class` | 相对范围 |

## ReceiverChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `RECEIVER_WRONG_CONTEXT` 1270 | `checkReceiverPlacement` 44 | `receiver.wrong.context` | 锚点 |
| `RECEIVER_STATIC_CONTEXT` 1290 | `checkReceiverPlacement` 87 | `receiver.static.context` | 锚点 |
| `RECEIVER_WRONG_POSITION` 1310 | `checkReceiverPlacement` 115 | `receiver.wrong.position` | 锚点 |
| `RECEIVER_TYPE_MISMATCH` 1333 | `checkReceiverType` 114 | `receiver.type.mismatch` | 带参数、锚点 |
| `RECEIVER_NAME_MISMATCH` 1356 | `checkReceiverType` 198 | `receiver.name.mismatch` | 带参数、锚点 |

## ControlFlowChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `CLASS_INITIALIZER_MUST_COMPLETE_NORMALLY` 2182 | `checkInitializerCompleteNormally` 46 | `class.initializer.must.complete.normally` | 默认 |
| `RECORD_COMPONENT_NOT_INITIALIZED` 2473 | `checkRecordComponentInitialized` 109 | `record.component.not.initialized` | 锚点、描述 |
| `ASSIGNMENT_TO_FINAL_VARIABLE` 5606 | `checkCannotWriteToFinal` 157 | `assignment.to.final.variable` | 带参数、描述 |
| `STATEMENT_UNREACHABLE_LOOP_BODY` 6347 | `checkUnreachableStatement` 139 | `statement.unreachable.loop.body` | 默认 |
| `STATEMENT_UNREACHABLE` 6366 | `checkUnreachableStatement` 155 | `statement.unreachable` | 锚点 |
| `RETURN_MISSING` 7743 | `checkMissingReturn` 151 | `return.missing` | 带参数 |
| `FIELD_NOT_INITIALIZED` 7807 | `checkFinalFieldInitialized` 40 | `field.not.initialized` | 相对范围、描述 |
| `VARIABLE_NOT_INITIALIZED` 7850 | `checkVariableInitializedBeforeUsage` 36 | `variable.not.initialized` | 带参数、描述 |
| `VARIABLE_ALREADY_ASSIGNED` 7908 | `checkFinalVariableMightAlreadyHaveBeenAssignedTo` 86 | `variable.already.assigned` | 带参数、描述 |
| `VARIABLE_ALREADY_ASSIGNED_CONSTRUCTOR` 7928 | `checkFinalVariableMightAlreadyHaveBeenAssignedTo` 98 | `variable.already.assigned.constructor` | 带参数、描述 |
| `VARIABLE_ALREADY_ASSIGNED_FIELD` 7948 | `checkFinalVariableMightAlreadyHaveBeenAssignedTo` 104 | `variable.already.assigned.field` | 带参数、描述 |
| `VARIABLE_ALREADY_ASSIGNED_INITIALIZER` 7968 | `checkFinalVariableMightAlreadyHaveBeenAssignedTo` 110 | `variable.already.assigned.initializer` | 带参数、描述 |
| `VARIABLE_ASSIGNED_IN_LOOP` 7988 | `checkFinalVariableMightAlreadyHaveBeenAssignedTo` 92 | `variable.assigned.in.loop` | 带参数、描述 |
| `VARIABLE_MUST_BE_FINAL` 8008 | `checkVariableMustBeFinal` 141 | `variable.must.be.final` | 带参数、描述 |
| `VARIABLE_MUST_BE_EFFECTIVELY_FINAL` 8039 | `checkVariableMustBeFinal` 135 | `variable.must.be.effectively.final` | 带参数、描述 |
| `VARIABLE_MUST_BE_EFFECTIVELY_FINAL_LAMBDA` 8052 | `checkVariableMustBeFinal` 184 | `variable.must.be.effectively.final.lambda` | 带参数 |
| `VARIABLE_MUST_BE_EFFECTIVELY_FINAL_GUARD` 8065 | `checkVariableMustBeFinal` 241 | `variable.must.be.effectively.final.guard` | 带参数 |

## FunctionChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `LAMBDA_PARAMETERS_INCONSISTENT_VAR` 605 | `checkConsistentParameterDeclaration` 64 | `lambda.parameters.inconsistent.var` | 默认 |
| `LAMBDA_SEALED` 614 | `checkExtendsSealedClass` 54 | `lambda.sealed` | 默认 |
| `LAMBDA_SAM_GENERIC` 632 | `getFunctionalInterfaceError` 511 | `lambda.sam.generic` | 默认 |
| `LAMBDA_TARGET_NOT_INTERFACE` 641 | `getFunctionalInterfaceError` 574 | `lambda.target.not.interface` | 带参数 |
| `LAMBDA_INFERENCE_ERROR` 664 | `checkLambdaInferenceFailure` 158 | `lambda.inference.error` | 带参数、描述 |
| `LAMBDA_RETURN_TYPE_ERROR` 686 | `lambda$checkLambdaTypeApplicability$0` 4 | `lambda.return.type.error` | 带参数、描述 |
| `LAMBDA_WRONG_NUMBER_OF_PARAMETERS` 716 | `checkParametersCompatible` 66 | `lambda.wrong.number.of.parameters` | 带参数、锚点、描述 |
| `LAMBDA_INCOMPATIBLE_PARAMETER_TYPES` 739 | `checkParametersCompatible` 171 | `lambda.incompatible.parameter.types` | 带参数、描述 |
| `METHOD_REFERENCE_SEALED` 748 | `checkExtendsSealedClass` 85 | `method.reference.sealed` | 默认 |
| `METHOD_REFERENCE_RAW_CONSTRUCTOR` 766 | `checkRawConstructorReference` 79 | `method.reference.raw.constructor` | 默认 |
| `METHOD_REFERENCE_QUALIFIER_CLASS_UNRESOLVED` 785 | `checkMethodReferenceQualifier` 87 | `method.reference.qualifier.class.unresolved` | 描述 |
| `METHOD_REFERENCE_QUALIFIER_WILDCARD` 794 | `checkMethodReferenceQualifier` 197 | `method.reference.qualifier.wildcard` | 默认 |
| `METHOD_REFERENCE_RETURN_TYPE_ERROR` 817 | `checkMethodReferenceReturnType` 35 | `method.reference.return.type.error` | 带参数、描述 |
| `METHOD_REFERENCE_INFERENCE_ERROR` 848 | `checkMethodReferenceResolve` 96 | `method.reference.inference.error` | 带参数、锚点、描述 |
| `METHOD_REFERENCE_UNRESOLVED_CONSTRUCTOR` 878 | `checkMethodReferenceResolve` 150 | `method.reference.unresolved.constructor` | 带参数、锚点、描述 |
| `METHOD_REFERENCE_UNRESOLVED_METHOD` 912 | `checkMethodReferenceResolve` 273 | `method.reference.unresolved.method` | 锚点、类型、描述 |
| `METHOD_REFERENCE_ABSTRACT_METHOD` 934 | `checkMethodReferenceContext` 196 | `method.reference.abstract.method` | 带参数、描述 |
| `METHOD_REFERENCE_NON_STATIC_METHOD_IN_STATIC_CONTEXT` 948 | `checkMethodReferenceContext` 262 | `method.reference.non.static.method.in.static.context` | 带参数 |
| `METHOD_REFERENCE_STATIC_METHOD_NON_STATIC_QUALIFIER` 962 | `checkMethodReferenceContext` 294 | `method.reference.static.method.non.static.qualifier` | 带参数 |
| `METHOD_REFERENCE_STATIC_METHOD_RECEIVER` 976 | `checkMethodReferenceContext` 326 | `method.reference.static.method.receiver` | 带参数 |
| `METHOD_REFERENCE_ENCLOSING_INSTANCE_NOT_IN_SCOPE` 998 | `checkMethodReferenceContext` 472 | `method.reference.enclosing.instance.not.in.scope` | 带参数、描述 |
| `METHOD_REFERENCE_PARAMETERIZED_QUALIFIER` 1007 | `checkMethodReferenceContext` 403 | `method.reference.parameterized.qualifier` | 默认 |
| `REFERENCE_AMBIGUOUS` 6224 | `checkMethodReferenceResolve` 192、`ExpressionChecker.checkUnresolvedReference` 249 | `reference.ambiguous` | 带参数、类型、锚点、描述 |

## PatternChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `PATTERN_TYPE_PATTERN_EXPECTED` 4608 | `checkPatternVariableRequired` 53 | `pattern.type.pattern.expected` | 带参数 |
| `PATTERN_DECONSTRUCTION_VARIABLE` 4617 | `checkDeconstructionVariable` 24 | `pattern.deconstruction.variable` | 默认 |
| `PATTERN_DECONSTRUCTION_ANNOTATION` 4626 | `lambda$checkDeconstructionPattern$0` 4 | `pattern.deconstruction.annotation` | 默认 |
| `PATTERN_UNSAFE_CAST` 4649 | `checkUncheckedPatternConversion` 122 | `pattern.unsafe.cast` | 带参数、描述 |
| `PATTERN_NOT_EXHAUSTIVE` 4672 | `checkDeconstructionPattern` 195, 223 | `pattern.not.exhaustive` | 带参数、描述 |
| `PATTERN_DECONSTRUCTION_REQUIRES_RECORD` 4692 | `checkDeconstructionErrors` 73 | `pattern.deconstruction.requires.record` | 描述 |
| `PATTERN_CANNOT_INFER_TYPE` 4715 | `checkDeconstructionErrors` 98 | `pattern.cannot.infer.type` | 带参数、描述 |
| `PATTERN_DECONSTRUCTION_COUNT_MISMATCH` 4754 | `checkDeconstructionErrors` 441 | `pattern.deconstruction.count.mismatch` | 带参数、相对范围、跳转、描述 |
| `PATTERN_INSTANCEOF_SUPERTYPE` 4785 | `checkInstanceOfPatternSupertype` 130 | `pattern.instanceof.supertype` | 带参数、锚点、描述 |
| `PATTERN_INSTANCEOF_EQUALS` 4816 | `checkInstanceOfPatternSupertype` 111 | `pattern.instanceof.equals` | 带参数、锚点、描述 |
| `CAST_INCONVERTIBLE` 4891 | `checkDeconstructionErrors` 302、`ExpressionChecker.checkInconvertibleTypeCast` 100、`ExpressionChecker.checkInstanceOfApplicable` 187 | `cast.inconvertible` | 带参数、描述 |
| `CALL_PARSED_AS_DECONSTRUCTION_PATTERN` 6792 | `checkMalformedDeconstructionPatternInCase` 197 | `call.parsed.as.deconstruction.pattern` | 默认 |

## ModuleChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `REFERENCE_PACKAGE_NOT_FOUND` 6320 | `checkAccess` 61 | `reference.package.not.found` | 带参数、描述 |
| `MODIFIER_NOT_ALLOWED` 6659 | `lambda$checkModifiers$0` 29、`ModifierChecker.checkNotAllowedModifier` 1276 | `modifier.not.allowed` | 带参数、描述 |
| `MODULE_NO_PACKAGE` 8074 | `checkPackageStatement` 27 | `module.no.package` | 默认 |
| `MODULE_CONFLICTING_PACKAGES` 8094 | `checkPackageStatement` 83, 330 | `module.conflicting.packages` | 带参数、描述 |
| `MODULE_FILE_WRONG_NAME` 8113 | `checkFileName` 32 | `module.file.wrong.name` | 相对范围 |
| `MODULE_FILE_DUPLICATE` 8135 | `checkFileDuplicates` 170 | `module.file.duplicate` | 带参数、相对范围 |
| `MODULE_DUPLICATE_REQUIRES` 8157 | `checkDuplicateStatements` 20 | `module.duplicate.requires` | 带参数、描述 |
| `MODULE_DUPLICATE_EXPORTS` 8178 | `checkDuplicateStatements` 38 | `module.duplicate.exports` | 带参数、描述 |
| `MODULE_DUPLICATE_OPENS` 8199 | `checkDuplicateStatements` 56 | `module.duplicate.opens` | 带参数、描述 |
| `MODULE_DUPLICATE_USES` 8221 | `checkDuplicateStatements` 74 | `module.duplicate.uses` | 带参数、描述 |
| `MODULE_DUPLICATE_PROVIDES` 8243 | `checkDuplicateStatements` 92 | `module.duplicate.provides` | 带参数、描述 |
| `MODULE_CONFLICTING_READS` 8271 | `checkClashingReads` 22 | `module.conflicting.reads` | 带参数、相对范围、描述 |
| `MODULE_FILE_WRONG_LOCATION` 8293 | `checkFileLocation` 62 | `module.file.wrong.location` | 带参数、相对范围 |
| `MODULE_OPENS_IN_WEAK_MODULE` 8306 | `checkHostModuleStrength` 56 | `module.opens.in.weak.module` | 带参数 |
| `MODULE_SERVICE_ENUM` 8334 | `checkServiceReference` 56 | `module.service.enum` | 带参数、锚点、描述 |
| `MODULE_SERVICE_ALIEN` 8353 | `checkServiceImplementations` 206 | `module.service.alien` | 锚点 |
| `MODULE_NOT_FOUND` 8377 | `reportUnresolvedJavaModule` 100 | `module.not.found` | 类型、描述 |
| `MODULE_NOT_ON_PATH` 8395 | `reportUnresolvedJavaModule` 117 | `module.not.on.path` | 描述 |
| `MODULE_CYCLIC_DEPENDENCE` 8416 | `checkModuleReference` 92, 133 | `module.cyclic.dependence` | 带参数、描述 |
| `MODULE_DUPLICATE_IMPLEMENTATION` 8442 | `checkServiceImplementations` 108 | `module.duplicate.implementation` | 锚点、描述 |
| `MODULE_SERVICE_PROVIDER_TYPE` 8470 | `checkServiceImplementations` 279 | `module.service.provider.type` | 带参数、锚点、描述 |
| `MODULE_SERVICE_NO_CONSTRUCTOR` 8498 | `checkServiceImplementations` 392 | `module.service.no.constructor` | 带参数、锚点、描述 |
| `MODULE_SERVICE_ABSTRACT` 8526 | `checkServiceImplementations` 323 | `module.service.abstract` | 带参数、锚点、描述 |
| `MODULE_SERVICE_INNER` 8554 | `checkServiceImplementations` 364 | `module.service.inner` | 带参数、锚点、描述 |
| `MODULE_SERVICE_IMPLEMENTATION_TYPE` 8576 | `checkServiceImplementations` 412 | `module.service.implementation.type` | 带参数、锚点 |
| `MODULE_DUPLICATE_EXPORTS_TARGET` 8594 | `checkDuplicateModuleReferences` 122 | `module.duplicate.exports.target` | 描述 |
| `MODULE_DUPLICATE_OPENS_TARGET` 8612 | `checkDuplicateModuleReferences` 128 | `module.duplicate.opens.target` | 描述 |
| `MODULE_REFERENCE_PACKAGE_NOT_FOUND` 8638 | `checkPackageReference` 54 | `module.reference.package.not.found` | 锚点、描述 |
| `MODULE_REFERENCE_PACKAGE_EMPTY` 8664 | `checkPackageReference` 60 | `module.reference.package.empty` | 锚点、描述 |
| `MODULE_ACCESS_FROM_NAMED` 8684 | `accessError` 82 | `module.access.from.named` | 带参数、描述 |
| `MODULE_ACCESS_FROM_UNNAMED` 8704 | `accessError` 88 | `module.access.from.unnamed` | 带参数、描述 |
| `MODULE_ACCESS_TO_UNNAMED` 8724 | `accessError` 94 | `module.access.to.unnamed` | 带参数、描述 |
| `MODULE_ACCESS_PACKAGE_BAD_NAME` 8744 | `accessError` 100 | `module.access.package.bad.name` | 带参数、描述 |
| `MODULE_ACCESS_BAD_NAME` 8764 | `accessError` 106 | `module.access.bad.name` | 带参数、描述 |
| `MODULE_ACCESS_PACKAGE_NOT_IN_GRAPH` 8784 | `accessError` 112 | `module.access.package.not.in.graph` | 带参数、描述 |
| `MODULE_ACCESS_NOT_IN_GRAPH` 8804 | `accessError` 118 | `module.access.not.in.graph` | 带参数、描述 |
| `MODULE_ACCESS_PACKAGE_DOES_NOT_READ` 8824 | `accessError` 124 | `module.access.package.does.not.read` | 带参数、描述 |
| `MODULE_ACCESS_DOES_NOT_READ` 8844 | `accessError` 130 | `module.access.does.not.read` | 带参数、描述 |
| `MODULE_ACCESS_JPS_DEPENDENCY_PROBLEM` 8864 | `accessError` 136 | `module.access.jps.dependency.problem` | 带参数、描述 |

## ModifierChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `MODIFIER_REPEATED` 6682 | `checkIllegalModifierCombination` 94 | `modifier.repeated` | 带参数、描述 |
| `MODIFIER_INCOMPATIBLE` 6705 | `checkIllegalModifierCombination` 112 | `modifier.incompatible` | 带参数、描述 |
| `MODIFIER_NOT_ALLOWED_LOCAL_CLASS` 6728 | `checkNotAllowedModifier` 558 | `modifier.not.allowed.local.class` | 带参数、描述 |
| `MODIFIER_NOT_ALLOWED_NON_SEALED` 6743 | `checkNotAllowedModifier` 634 | `modifier.not.allowed.non.sealed` | 带参数 |
| `ACCESS_PRIVATE` 7302 | `reportAccessProblem` 47 | `access.private` | 带参数、相对范围、描述 |
| `ACCESS_PROTECTED` 7332 | `reportAccessProblem` 74 | `access.protected` | 带参数、相对范围、描述 |
| `ACCESS_PACKAGE_LOCAL` 7362 | `reportAccessProblem` 124 | `access.package.local` | 带参数、相对范围、描述 |
| `ACCESS_GENERIC_PROBLEM` 7392 | `reportAccessProblem` 163 | `access.generic.problem` | 带参数、相对范围、描述 |

## ExpressionChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `PACKAGE_CLASHES_WITH_CLASS` 1604 | `checkPackageAndClassConflict` 86 | `package.clashes.with.class` | 描述 |
| `CLASS_NOT_ENCLOSING` 2023 | `checkIllegalEnclosingUsage` 53 | `class.not.enclosing` | 带参数、描述 |
| `CLASS_CANNOT_BE_REFERENCED_FROM_STATIC_CONTEXT` 2045 | `checkIllegalEnclosingUsage` 81 | `class.cannot.be.referenced.from.static.context` | 带参数、描述 |
| `CLASS_OR_PACKAGE_EXPECTED` 2238 | `checkClassReferenceAfterQualifier` 159 | `class.or.package.expected` | 带参数、锚点 |
| `INSTANTIATION_LOCAL_CLASS_WRONG_STATIC_CONTEXT` 2299 | `checkCreateInnerClassFromStaticContext` 129 | `instantiation.local.class.wrong.static.context` | 带参数、描述 |
| `TYPE_PARAMETER_INFERRED_TYPE_NOT_WITHIN_EXTEND_BOUND` 3032 | `checkInferredTypeArguments` 118 | `type.parameter.inferred.type.not.within.extend.bound` | 带参数、描述 |
| `TYPE_PARAMETER_INFERRED_TYPE_NOT_WITHIN_IMPLEMENT_BOUND` 3055 | `checkInferredTypeArguments` 124 | `type.parameter.inferred.type.not.within.implement.bound` | 带参数、描述 |
| `EXCEPTION_UNHANDLED_CLOSE` 3873 | `checkUnhandledCloserExceptions` 37 | `exception.unhandled` | 带参数、类型、描述 |
| `TYPE_INACCESSIBLE` 4042 | `checkInferredReturnTypeAccessible` 88、`SwitchChecker.checkSwitchSelectorType` 125 | `type.inaccessible` | 带参数、描述 |
| `TYPE_RESTRICTED_IDENTIFIER` 4181 | `checkRestrictedIdentifierReference` 43 | `type.restricted.identifier` | 锚点、描述 |
| `LVTI_SELF_REFERENCED` 4243 | `checkVarTypeSelfReferencing` 50 | `lvti.self.referenced` | 带参数、描述 |
| `ARRAY_ILLEGAL_INITIALIZER` 4531 | `checkArrayInitializerCompatibleTypes` 44 | `array.illegal.initializer` | 带参数、描述 |
| `ARRAY_INITIALIZER_NOT_ALLOWED` 4540 | `checkArrayInitializerApplicable` 98 | `array.initializer.not.allowed` | 默认 |
| `ARRAY_TYPE_EXPECTED` 4563 | `checkValidArrayAccessExpression` 38 | `array.type.expected` | 带参数、描述 |
| `CAST_INTERSECTION_NOT_INTERFACE` 4900 | `checkIntersectionInTypeCast` 180 | `cast.intersection.not.interface` | 默认 |
| `CAST_INTERSECTION_UNEXPECTED_TYPE` 4909 | `checkIntersectionInTypeCast` 201 | `cast.intersection.unexpected.type` | 默认 |
| `CAST_INTERSECTION_REPEATED_INTERFACE` 4918 | `checkIntersectionInTypeCast` 234 | `cast.intersection.repeated.interface` | 默认 |
| `CAST_INTERSECTION_INHERITANCE_CLASH` 4941 | `checkIntersectionInTypeCast` 353 | `cast.intersection.inheritance.clash` | 带参数、描述 |
| `RESOURCE_DECLARATION_OR_VARIABLE_EXPECTED` 4950 | `checkResourceVariableIsFinal` 130 | `resource.declaration.or.variable.expected` | 默认 |
| `EXPRESSION_EXPECTED` 5410 | `checkExpressionRequired` 87 | `expression.expected` | 默认 |
| `EXPRESSION_SUPER_UNQUALIFIED_DEFAULT_METHOD` 5419 | `checkUnqualifiedSuperInDefaultMethod` 77 | `expression.super.unqualified.default.method` | 带参数 |
| `EXPRESSION_SUPER_DOT_EXPECTED` 5439 | `checkSuperExpressionInIllegalContext` 43 | `expression.super.dot.expected` | 相对范围 |
| `EXPRESSION_SUPER_NOT_ENCLOSING_CLASS` 5461 | `checkSuperExpressionInIllegalContext` 190 | `expression.super.not.enclosing.class` | 带参数、描述 |
| `EXPRESSION_SUPER_BAD_QUALIFIER_REDUNDANT_EXTENDED` 5483 | `checkSuperExpressionInIllegalContext` 334 | `expression.super.bad.qualifier.redundant.extended` | 带参数、描述 |
| `EXPRESSION_SUPER_BAD_QUALIFIER_METHOD_OVERRIDDEN` 5513 | `checkSuperExpressionInIllegalContext` 388 | `expression.super.bad.qualifier.method.overridden` | 带参数、锚点、描述 |
| `EXPRESSION_SUPER_NO_ENCLOSING_INSTANCE` 5534 | `checkSuperExpressionInIllegalContext` 424 | `expression.super.no.enclosing.instance` | 带参数、描述 |
| `EXPRESSION_QUALIFIED_CLASS_EXPECTED` 5545 | `checkQualifier` 57 | `expression.qualified.class.expected` | 默认 |
| `ASSIGNMENT_DECLARED_OUTSIDE_GUARD` 5585 | `checkOutsideDeclaredCantBeAssignmentInGuard` 102 | `assignment.declared.outside.guard` | 带参数、描述 |
| `LVALUE_VARIABLE_EXPECTED` 5615 | `checkVariableExpected` 30 | `lvalue.variable.expected` | 默认 |
| `UNARY_OPERATION_VARIABLE_EXPECTED` 5624 | `checkVariableExpected` 54 | `unary.operation.variable.expected` | 默认 |
| `BINARY_OPERATOR_NOT_APPLICABLE` 5655 | `checkAssignmentOperatorApplicable` 105、`checkPolyadicOperatorApplicable` 140 | `binary.operator.not.applicable` | 带参数、锚点、描述 |
| `UNARY_OPERATOR_NOT_APPLICABLE` 5678 | `checkUnaryOperatorApplicable` 61 | `unary.operator.not.applicable` | 带参数、描述 |
| `NEW_EXPRESSION_QUALIFIED_MALFORMED` 5696 | `checkQualifiedNew` 33 | `new.expression.qualified.malformed` | 默认 |
| `NEW_EXPRESSION_QUALIFIED_STATIC_CLASS` 5705 | `checkQualifiedNew` 64 | `new.expression.qualified.static.class` | 带参数 |
| `NEW_EXPRESSION_QUALIFIED_ANONYMOUS_IMPLEMENTS_INTERFACE` 5714 | `checkQualifiedNew` 120 | `new.expression.qualified.anonymous.implements.interface` | 带参数 |
| `NEW_EXPRESSION_QUALIFIED_QUALIFIED_CLASS_REFERENCE` 5723 | `checkQualifiedNew` 163 | `new.expression.qualified.qualified.class.reference` | 默认 |
| `NEW_EXPRESSION_ANONYMOUS_IMPLEMENTS_INTERFACE_WITH_TYPE_ARGUMENTS` 5750 | `checkConstructorCall` 244 | `new.expression.anonymous.implements.interface.with.type.arguments` | 默认 |
| `NEW_EXPRESSION_UNRESOLVED_CONSTRUCTOR` 5808 | `checkConstructorCall` 435 | `new.expression.unresolved.constructor` | 带参数、锚点、跳转、描述 |
| `REFERENCE_FIELD_FORWARD` 5950 | `checkIllegalForwardReferenceToField` 66 | `reference.field.forward` | 带参数、描述 |
| `REFERENCE_FIELD_SELF` 5972 | `checkIllegalForwardReferenceToField` 72 | `reference.field.self` | 带参数、描述 |
| `REFERENCE_ENUM_FORWARD` 5994 | `checkIllegalForwardReferenceToField` 47 | `reference.enum.forward` | 带参数、描述 |
| `REFERENCE_ENUM_SELF` 6016 | `checkIllegalForwardReferenceToField` 53 | `reference.enum.self` | 带参数、描述 |
| `REFERENCE_QUALIFIER_NOT_EXPRESSION` 6034 | `checkReference` 137 | `reference.qualifier.not.expression` | 类型 |
| `REFERENCE_QUALIFIER_PRIMITIVE` 6070 | `checkUnresolvedReference` 336 | `reference.qualifier.primitive` | 带参数、类型、锚点、描述 |
| `REFERENCE_IMPLICIT_CLASS` 6153 | `checkUnresolvedReference` 386 | `reference.implicit.class` | 类型、描述、锚点 |
| `REFERENCE_CLASS_IN_DEFAULT_PACKAGE` 6188 | `checkReference` 246 | `reference.class.in.default.package` | 带参数、类型、描述、锚点 |
| `REFERENCE_NON_STATIC_FROM_STATIC_CONTEXT` 6259 | `checkReference` 401、`checkAmbiguousMethodCallIdentifier` 232 | `reference.non.static.from.static.context` | 带参数、类型、锚点、描述 |
| `REFERENCE_SELECT_FROM_TYPE_PARAMETER` 6298 | `checkSelectFromTypeParameter` 111 | `reference.select.from.type.parameter` | 默认 |
| `CALL_EXPECTED` 6783 | `checkMethodCall` 428 | `call.expected` | 默认 |
| `CALL_STATIC_INTERFACE_METHOD_QUALIFIER` 6803 | `checkStaticInterfaceCallQualifier` 256 | `call.static.interface.method.qualifier` | 默认 |
| `CALL_FORMAL_VARARGS_ELEMENT_TYPE_INACCESSIBLE_HERE` 6833 | `checkVarargParameterErasureToBeAccessible` 122 | `call.formal.varargs.element.type.inaccessible.here` | 带参数、锚点、描述 |
| `CALL_TYPE_INFERENCE_ERROR` 6864 | `checkIncompatibleType` 158 | `call.type.inference.error` | 带参数、相对范围、描述 |
| `CALL_WRONG_ARGUMENTS` 6902 | `checkIncompatibleCall` 152, 218 | `call.wrong.arguments` | 带参数、提示、跳转、描述 |
| `CALL_UNRESOLVED` 6936 | `checkAmbiguousMethodCallArguments` 220 | `call.unresolved` | 带参数、锚点、跳转、描述 |
| `CALL_UNRESOLVED_NAME` 6972 | `checkAmbiguousMethodCallIdentifier` 448 | `call.unresolved.name` | 带参数、相对范围、类型、描述 |
| `CALL_AMBIGUOUS` 7018 | `checkAmbiguousMethodCallArguments` 112 | `call.ambiguous` | 带参数、锚点、跳转、描述、提示 |
| `CALL_AMBIGUOUS_NO_MATCH` 7054 | `checkAmbiguousMethodCallIdentifier` 337 | `call.ambiguous.no.match` | 带参数、相对范围、类型、描述 |
| `CALL_QUALIFIER_PRIMITIVE` 7090 | `checkAmbiguousMethodCallIdentifier` 395 | `call.qualifier.primitive` | 带参数、相对范围、类型、描述 |
| `CALL_DIRECT_ABSTRACT_METHOD_ACCESS` 7111 | `checkSuperAbstractMethodDirectCall` 56 | `call.direct.abstract.method.access` | 带参数、描述 |
| `CALL_CONSTRUCTOR_MUST_BE_FIRST_STATEMENT` 7130 | `checkConstructorCallProblems` 256 | `call.constructor.must.be.first.statement` | 描述 |
| `CALL_CONSTRUCTOR_ONLY_ALLOWED_IN_CONSTRUCTOR` 7149 | `checkConstructorCallProblems` 96 | `call.constructor.only.allowed.in.constructor` | 描述 |
| `CALL_CONSTRUCTOR_MUST_BE_TOP_LEVEL_STATEMENT` 7168 | `checkConstructorCallProblems` 206 | `call.constructor.must.be.top.level.statement` | 描述 |
| `CALL_CONSTRUCTOR_DUPLICATE` 7179 | `checkConstructorCallProblems` 157 | `call.constructor.duplicate` | 默认 |
| `CALL_CONSTRUCTOR_RECURSIVE` 7190 | `checkConstructorCallProblems` 285 | `call.constructor.recursive` | 默认 |
| `CALL_CONSTRUCTOR_RECORD_IN_CANONICAL` 7201 | `checkConstructorCallProblems` 125 | `call.constructor.record.in.canonical` | 默认 |
| `CALL_MEMBER_BEFORE_CONSTRUCTOR` 7231 | `checkMemberReferencedBeforeConstructorCalled` 1279 | `call.member.before.constructor` | 带参数、相对范围、描述 |
| `STRING_TEMPLATE_PROCESSOR_MISSING` 7249 | `checkTemplateExpression` 46 | `string.template.processor.missing` | 默认 |
| `STRING_TEMPLATE_RAW_PROCESSOR` 7272 | `checkTemplateExpression` 279 | `string.template.raw.processor` | 带参数、描述 |
| `UNDERSCORE_IDENTIFIER` 7549 | `checkUnderscore` 98 | `underscore.identifier` | 默认 |
| `UNDERSCORE_IDENTIFIER_UNNAMED` 7558 | `checkUnderscore` 92 | `underscore.identifier.unnamed` | 默认 |
| `UNDERSCORE_IDENTIFIER_LAMBDA` 7567 | `checkUnderscore` 172 | `underscore.identifier.lambda` | 默认 |
| `UNNAMED_VARIABLE_BRACKETS` 7586 | `checkUnnamedVariableDeclaration` 20 | `unnamed.variable.brackets` | 相对范围 |
| `UNNAMED_VARIABLE_WITHOUT_INITIALIZER` 7606 | `checkUnnamedVariableDeclaration` 72 | `unnamed.variable.without.initializer` | 相对范围 |
| `UNNAMED_FIELD_NOT_ALLOWED` 7626 | `checkUnnamedVariableDeclaration` 143 | `unnamed.field.not.allowed` | 相对范围 |
| `UNNAMED_METHOD_PARAMETER_NOT_ALLOWED` 7646 | `checkUnnamedVariableDeclaration` 113 | `unnamed.method.parameter.not.allowed` | 相对范围 |
| `UNNAMED_VARIABLE_NOT_ALLOWED_IN_THIS_CONTEXT` 7665 | `checkUnnamedVariableDeclaration` 161 | `unnamed.variable.not.allowed.in.this.context` | 相对范围 |
| `FIELD_INITIALIZED_BEFORE_CONSTRUCTOR_CALL` 7829 | `checkMemberReferencedBeforeConstructorCalled` 392 | `field.initialized.before.constructor.call` | 带参数、描述 |
| `VARIABLE_MUST_BE_FINAL_RESOURCE` 8019 | `checkResourceVariableIsFinal` 115 | `variable.must.be.final.resource` | 默认 |

## SwitchChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `YIELD_UNEXPECTED` 4490 | `checkYieldOutsideSwitchExpression` 22 | `yield.unexpected` | 默认 |
| `YIELD_VOID` 4499 | `checkYieldExpressionType` 28 | `yield.void` | 默认 |
| `PATTERN_EXPECTED_CLASS_OR_ARRAY_TYPE` 4828 | `checkLabelAndSelectorCompatibilityPattern` 332 | `pattern.expected.class.or.array.type` | 默认 |
| `SWITCH_RULE_SHOULD_PRODUCE_RESULT` 4970 | `checkSwitchExpressionHasResult` 118 | `switch.rule.should.produce.result` | 锚点 |
| `SWITCH_EXPRESSION_NO_RESULT` 4990 | `checkSwitchExpressionHasResult` 272 | `switch.expression.no.result` | 锚点 |
| `SWITCH_EXPRESSION_SHOULD_PRODUCE_RESULT` 5010 | `checkSwitchExpressionHasResult` 236 | `switch.expression.should.produce.result` | 锚点 |
| `SWITCH_EXPRESSION_CANNOT_BE_VOID` 5030 | `checkSwitchExpressionReturnTypeCompatible` 122 | `switch.expression.cannot.be.void` | 锚点 |
| `SWITCH_EXPRESSION_INCOMPATIBLE_TYPE` 5053 | `checkSwitchExpressionReturnTypeCompatible` 84 | `switch.expression.incompatible.type` | 带参数、描述 |
| `SWITCH_LABEL_EXPECTED` 5064 | `checkSwitchBlockStatements` 55, 376 | `switch.label.expected` | 默认 |
| `SWITCH_DIFFERENT_CASE_KINDS` 5084 | `checkSwitchBlockStatements` 392 | `switch.different.case.kinds` | 相对范围 |
| `SWITCH_SELECTOR_TYPE_INVALID` 5107 | `checkSwitchSelectorType` 81 | `switch.selector.type.invalid` | 带参数、描述 |
| `SWITCH_NULL_TYPE_INCOMPATIBLE` 5130 | `checkLabelSelectorCompatibility` 204 | `switch.null.type.incompatible` | 带参数、描述 |
| `SWITCH_LABEL_QUALIFIED_ENUM` 5141 | `checkLabelSelectorCompatibility` 322 | `switch.label.qualified.enum` | 默认 |
| `SWITCH_LABEL_CONSTANT_EXPECTED` 5153 | `checkLabelAndSelectorCompatibility` 96、`checkLabelAndSelectorCompatibilityPattern` 53 | `switch.label.constant.expected` | 默认 |
| `SWITCH_LABEL_UNEXPECTED` 5162 | `checkLabelAndSelectorCompatibilityPattern` 497 | `switch.label.unexpected` | 默认 |
| `SWITCH_DEFAULT_LABEL_CONTAINS_CASE` 5171 | `checkLabelAndSelectorCompatibility` 137、`checkCaseLabelCombination` 43 | `switch.default.label.contains.case` | 带参数 |
| `SWITCH_LABEL_PATTERN_EXPECTED` 5194 | `checkLabelAndSelectorCompatibilityPattern` 221 | `switch.label.pattern.expected` | 带参数、描述 |
| `SWITCH_LABEL_DUPLICATE` 5215 | `checkDuplicates` 112 | `switch.label.duplicate` | 带参数、描述 |
| `SWITCH_FALLTHROUGH_TO_PATTERN` 5224 | `checkFallThroughToPatternPrecedingCompleteNormally` 238 | `switch.fallthrough.to.pattern` | 默认 |
| `SWITCH_MULTIPLE_LABELS_WITH_PATTERN_VARIABLES` 5233 | `checkFallThroughFromPatternWithSeveralLabels` 219 | `switch.multiple.labels.with.pattern.variables` | 默认 |
| `SWITCH_DEFAULT_NULL_ORDER` 5242 | `checkCaseLabelCombination` 110 | `switch.default.null.order` | 带参数 |
| `SWITCH_DEFAULT_LABEL_NOT_ALLOWED` 5251 | `checkCaseLabelCombination` 215 | `switch.default.label.not.allowed` | 默认 |
| `SWITCH_NULL_LABEL_NOT_ALLOWED` 5260 | `checkCaseLabelCombination` 259 | `switch.null.label.not.allowed` | 默认 |
| `SWITCH_LABEL_COMBINATION_CONSTANTS_AND_PATTERNS` 5269 | `checkCaseLabelCombination` 309, 381 | `switch.label.combination.constants.and.patterns` | 默认 |
| `SWITCH_LABEL_COMBINATION_CONSTANTS_AND_PATTERNS_UNNAMED` 5278 | `checkCaseLabelCombination` 303, 375 | `switch.label.combination.constants.and.patterns.unnamed` | 默认 |
| `SWITCH_LABEL_MULTIPLE_PATTERNS` 5287 | `checkCaseLabelCombination` 411 | `switch.label.multiple.patterns` | 默认 |
| `SWITCH_LABEL_MULTIPLE_PATTERNS_UNNAMED` 5296 | `checkCaseLabelCombination` 448 | `switch.label.multiple.patterns.unnamed` | 默认 |
| `SWITCH_DOMINANCE_VIOLATION` 5318 | `checkDominance` 74 | `switch.dominance.violation` | 带参数、描述 |
| `SWITCH_UNCONDITIONAL_PATTERN_AND_DEFAULT` 5327 | `checkNoDefaultBranchAllowed` 45, 64 | `switch.unconditional.pattern.and.default` | 默认 |
| `SWITCH_DEFAULT_AND_BOOLEAN` 5336 | `checkNoDefaultBranchAllowed` 98 | `switch.default.and.boolean` | 默认 |
| `SWITCH_UNCONDITIONAL_PATTERN_AND_BOOLEAN` 5345 | `checkNoDefaultBranchAllowed` 121 | `switch.unconditional.pattern.and.boolean` | 默认 |
| `SWITCH_EMPTY` 5373 | `checkExhaustiveness` 68 | `switch.empty` | 锚点、描述 |
| `SWITCH_INCOMPLETE` 5401 | `checkExhaustiveness` 62 | `switch.incomplete` | 锚点、描述 |
| `REFERENCE_LOCAL_CLASS_OTHER_SWITCH_BRANCH` 5928 | `checkLocalClassReferencedFromAnotherSwitchBranch` 141 | `reference.local.class.other.switch.branch` | 带参数、类型、描述 |
| `STATEMENT_CASE_OUTSIDE_SWITCH` 6329 | `checkCaseStatement` 24 | `statement.case.outside.switch` | 默认 |
| `GUARD_MISPLACED` 6393 | `checkGuard` 75 | `guard.misplaced` | 默认 |
| `GUARD_EVALUATED_TO_FALSE` 6402 | `checkGuard` 151 | `guard.evaluated.to.false` | 默认 |

## StatementChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `EXCEPTION_MUST_BE_DISJOINT` 3896 | `checkCatchTypeIsDisjoint` 167 | `exception.must.be.disjoint` | 带参数、描述 |
| `EXCEPTION_ALREADY_CAUGHT` 3919 | `checkExceptionAlreadyCaught` 189 | `exception.already.caught` | 带参数、描述 |
| `EXCEPTION_NEVER_THROWN_TRY` 3942 | `checkSimpleCatchParameter` 91 | `exception.never.thrown.try` | 带参数、描述 |
| `EXCEPTION_NEVER_THROWN_TRY_MULTI` 3965 | `checkMultiCatchParameter` 159 | `exception.never.thrown.try.multi` | 带参数、描述 |
| `TYPE_VOID_NOT_ALLOWED` 4021 | `checkAssertStatementTypes` 98 | `type.void.not.allowed` | 默认 |
| `FOREACH_NOT_APPLICABLE` 4201 | `checkForeachExpressionTypeIsIterable` 39 | `foreach.not.applicable` | 描述 |
| `LABEL_WITHOUT_STATEMENT` 4374 | `checkLabelWithoutStatement` 21 | `label.without.statement` | 锚点 |
| `LABEL_DUPLICATE` 4402 | `checkLabelAlreadyInUse` 93 | `label.duplicate` | 锚点、描述 |
| `LABEL_UNRESOLVED` 4422 | `checkBreakTarget` 35、`checkContinueTarget` 35 | `label.unresolved` | 描述 |
| `LABEL_MUST_BE_LOOP` 4445 | `checkContinueTarget` 78 | `label.must.be.loop` | 带参数、描述 |
| `BREAK_OUTSIDE_SWITCH_OR_LOOP` 4454 | `checkBreakTarget` 52 | `break.outside.switch.or.loop` | 默认 |
| `BREAK_OUT_OF_SWITCH_EXPRESSION` 4463 | `checkBreakTarget` 101 | `break.out.of.switch.expression` | 默认 |
| `CONTINUE_OUTSIDE_LOOP` 4472 | `checkContinueTarget` 52 | `continue.outside.loop` | 默认 |
| `CONTINUE_OUT_OF_SWITCH_EXPRESSION` 4481 | `checkContinueTarget` 128 | `continue.out.of.switch.expression` | 默认 |
| `STATEMENT_INVALID` 6338 | `checkForStatement` 73 | `statement.invalid` | 默认 |
| `STATEMENT_BAD_EXPRESSION` 6375 | `checkNotAStatement` 145 | `statement.bad.expression` | 默认 |
| `STATEMENT_DECLARATION_NOT_ALLOWED` 6384 | `checkNotAStatement` 139 | `statement.declaration.not.allowed` | 默认 |
| `RETURN_OUTSIDE_SWITCH_EXPRESSION` 7677 | `checkReturnStatement` 33 | `return.outside.switch.expression` | 默认 |
| `RETURN_COMPACT_CONSTRUCTOR` 7689 | `checkReturnStatement` 99 | `return.compact.constructor` | 默认 |
| `RETURN_OUTSIDE_METHOD` 7701 | `checkReturnStatementType` 58 | `return.outside.method` | 默认 |
| `RETURN_VALUE_MISSING` 7715 | `checkReturnStatementType` 262 | `return.value.missing` | 带参数 |
| `RETURN_FROM_CONSTRUCTOR` 7729 | `checkReturnStatementType` 196 | `return.from.constructor` | 带参数 |
| `RETURN_FROM_VOID_METHOD` 7757 | `checkReturnStatementType` 202 | `return.from.void.method` | 带参数 |
| `RETURN_BEFORE_EXPLICIT_CONSTRUCTOR_CALL` 7779 | `checkReturnStatement` 150 | `return.before.explicit.constructor.call` | 带参数、描述 |
| `VARIABLE_ALREADY_DEFINED` 7887 | `checkVariableAlreadyDefined` 22 | `variable.already.defined` | 带参数、锚点、描述、提示 |

## LiteralChecker

| 定义及初始化偏移 | 读取处及偏移 | 消息键 | 上下文与覆盖项 |
|---|---|---|---|
| `LITERAL_ILLEGAL_UNDERSCORE` 6451 | `checkUnderscores` 207 | `literal.illegal.underscore` | 默认 |
| `LITERAL_HEXADECIMAL_NO_DIGITS` 6460 | `getLiteralExpressionParsingError` 328, 477 | `literal.hexadecimal.no.digits` | 默认 |
| `LITERAL_BINARY_NO_DIGITS` 6469 | `getLiteralExpressionParsingError` 355, 504 | `literal.binary.no.digits` | 默认 |
| `LITERAL_INTEGER_TOO_LARGE` 6478 | `getLiteralExpressionParsingError` 388 | `literal.integer.too.large` | 默认 |
| `LITERAL_LONG_TOO_LARGE` 6487 | `getLiteralExpressionParsingError` 537 | `literal.long.too.large` | 默认 |
| `LITERAL_FLOATING_MALFORMED` 6496 | `getLiteralExpressionParsingError` 564 | `literal.floating.malformed` | 默认 |
| `LITERAL_FLOATING_TOO_LARGE` 6505 | `getLiteralExpressionParsingError` 604, 679 | `literal.floating.too.large` | 默认 |
| `LITERAL_FLOATING_TOO_SMALL` 6514 | `getLiteralExpressionParsingError` 639, 714 | `literal.floating.too.small` | 默认 |
| `LITERAL_CHARACTER_ILLEGAL_ESCAPE` 6537 | `getLiteralExpressionParsingError` 826 | `literal.character.illegal.escape` | 带参数、相对范围 |
| `LITERAL_CHARACTER_TOO_LONG` 6546 | `getLiteralExpressionParsingError` 866 | `literal.character.too.long` | 默认 |
| `LITERAL_CHARACTER_EMPTY` 6555 | `getLiteralExpressionParsingError` 889 | `literal.character.empty` | 默认 |
| `LITERAL_CHARACTER_UNCLOSED` 6564 | `getLiteralExpressionParsingError` 768 | `literal.character.unclosed` | 默认 |
| `LITERAL_STRING_ILLEGAL_ESCAPE` 6587 | `getLiteralExpressionParsingError` 1059, 1197、`checkFragmentError` 163 | `literal.string.illegal.escape` | 带参数、相对范围 |
| `LITERAL_STRING_ILLEGAL_LINE_END` 6596 | `getLiteralExpressionParsingError` 1001、`checkFragmentError` 88 | `literal.string.illegal.line.end` | 默认 |
| `LITERAL_TEXT_BLOCK_UNCLOSED` 6616 | `getLiteralExpressionParsingError` 1110 | `literal.text.block.unclosed` | 相对范围 |
| `LITERAL_TEXT_BLOCK_NO_NEW_LINE` 6636 | `checkTextBlockNewlineAfterOpeningQuotes` 64 | `literal.text.block.no.new.line` | 相对范围 |
