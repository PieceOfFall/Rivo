# Java 声明怎样进入候选索引

IU-263.8311.190。上游见[声明树的次序和索引构造](stub-lifecycle.md)。下表由同版 JAR 的 JVM 指令生成，核对 `JavaStubRegistryExtension.register` 中的 getstatic、构造调用和注册偏移，并以反编译方法逐条复核。`JavaStubElementTypePsiElementMappingRegistry` 列对应构造函数的注册偏移，另与 lambda 的实际 new 类型交叉检查。

`register` 在 8 先加载 PSI 映射服务。40 个序列化绑定对应 27 个实现，39 个轻量构造绑定对应 26 个实现，AST 节点绑定覆盖后 39 项。文件根由解析定义和 JavaLightStubBuilder 单独创建。`createPsi` 在未找到注册工厂时取节点自己的 PSI。这里的 PSI 列针对 AST 建对象，已有 stub 的 `createPsi(stub)` 还会受文件的 PSI 工厂影响。

## 三组绑定

| 节点 | 序列化器注册 | 轻量工厂注册 | AST 转 PSI 注册 |
|---|---|---|---|
| `JAVA_FILE` | `JavaFileSerializer` 23 | — | — |
| `LITERAL_EXPRESSION` | `JavaLiteralExpressionStubSerializer` 42 | `JavaLiteralExpressionStubFactory` 58 | `PsiLiteralExpressionImpl` 336 |
| `MODIFIER_LIST` | `JavaModifierListSerializer` 77 | `JavaModifierListStubFactory` 93 | `PsiModifierListImpl` 96 |
| `ANNOTATION` | `JavaAnnotationStubSerializer` 112 | `JavaAnnotationStubFactory` 128 | `PsiAnnotationImpl` 72 |
| `ANNOTATION_PARAMETER_LIST` | `JavaAnnotationParameterListStubSerializer` 147 | `JavaAnnotationParameterListStubFactory` 163 | `PsiAnnotationParamListImpl` 84 |
| `NAME_VALUE_PAIR` | `JavaNameValuePairStubSerializer` 182 | `JavaNameValuePairStubFactory` 198 | `PsiNameValuePairImpl` 480 |
| `LAMBDA_EXPRESSION` | `LambdaExpressionStubSerializer` 217 | `LambdaExpressionStubFactory` 233 | `PsiLambdaExpressionImpl` 348 |
| `METHOD_REF_EXPRESSION` | `MethodReferenceStubSerializer` 252 | `MethodReferenceStubFactory` 268 | `PsiMethodReferenceExpressionImpl` 360 |
| `PARAMETER_LIST` | `JavaParameterListStubSerializer` 287 | `JavaParameterListStubFactory` 303 | `PsiParameterListImpl` 120 |
| `PARAMETER` | `JavaParameterStubSerializer` 322 | `JavaParameterStubFactory` 338 | `PsiParameterImpl` 108 |
| `TYPE_PARAMETER` | `JavaTypeParameterStubSerializer` 357 | `JavaTypeParameterStubFactory` 373 | `PsiTypeParameterImpl` 132 |
| `TYPE_PARAMETER_LIST` | `JavaTypeParameterListStubSerializer` 392 | `JavaTypeParameterListStubFactory` 408 | `PsiTypeParameterListImpl` 144 |
| `CLASS_INITIALIZER` | `JavaClassInitializerStubSerializer` 427 | `JavaClassInitializerStubFactory` 443 | `PsiClassInitializerImpl` 204 |
| `IMPORT_LIST` | `JavaImportListStubSerializer` 462 | `JavaImportListStubFactory` 478 | `PsiImportListImpl` 216 |
| `MODULE` | `JavaModuleStubSerializer` 497 | `JavaModuleStubFactory` 513 | `PsiJavaModuleImpl` 372 |
| `REQUIRES_STATEMENT` | `JavaRequiresStatementStubSerializer` 532 | `JavaRequiresStatementStubFactory` 548 | `PsiRequiresStatementImpl` 384 |
| `USES_STATEMENT` | `JavaUsesStatementStubSerializer` 567 | `JavaUsesStatementStubFactory` 583 | `PsiUsesStatementImpl` 420 |
| `PROVIDES_STATEMENT` | `JavaProvidesStatementStubSerializer` 602 | `JavaProvidesStatementStubFactory` 618 | `PsiProvidesStatementImpl` 432 |
| `RECORD_COMPONENT` | `JavaRecordComponentStubSerializer` 637 | `JavaRecordComponentStubFactory` 653 | `PsiRecordComponentImpl` 456 |
| `RECORD_HEADER` | `JavaRecordHeaderStubSerializer` 672 | `JavaRecordHeaderStubFactory` 688 | `PsiRecordHeaderImpl` 468 |
| `PACKAGE_STATEMENT` | `JavaPackageStatementStubSerializer` 707 | `JavaPackageStatementStubFactory` 723 | `PsiPackageStatementImpl` 444 |
| `EXPORTS_STATEMENT` | `JavaPackageAccessibilityStatementStubSerializer` 742 | `JavaPackageAccessibilityStatementStubFactory` 758 | `PsiPackageAccessibilityStatementImpl` 396 |
| `OPENS_STATEMENT` | `JavaPackageAccessibilityStatementStubSerializer` 777 | `JavaPackageAccessibilityStatementStubFactory` 793 | `PsiPackageAccessibilityStatementImpl` 408 |
| `CLASS` | `JavaClassStubSerializer` 812 | `JavaClassStubFactory` 828 | `PsiClassImpl` 24 |
| `IMPLICIT_CLASS` | `JavaClassStubSerializer` 847 | `JavaClassStubFactory` 863 | `PsiImplicitClassImpl` 36 |
| `ANONYMOUS_CLASS` | `JavaClassStubSerializer` 882 | `JavaClassStubFactory` 898 | `PsiAnonymousClassImpl` 48 |
| `ENUM_CONSTANT_INITIALIZER` | `JavaClassStubSerializer` 917 | `JavaClassStubFactory` 933 | `PsiEnumConstantInitializerImpl` 60 |
| `METHOD` | `JavaMethodStubSerializer` 952 | `JavaMethodStubFactory` 968 | `PsiMethodImpl` 156 |
| `ANNOTATION_METHOD` | `JavaMethodStubSerializer` 987 | `JavaMethodStubFactory` 1003 | `PsiAnnotationMethodImpl` 168 |
| `FIELD` | `JavaFieldStubSerializer` 1022 | `JavaFieldStubFactory` 1038 | `PsiFieldImpl` 180 |
| `ENUM_CONSTANT` | `JavaFieldStubSerializer` 1057 | `JavaFieldStubFactory` 1073 | `PsiEnumConstantImpl` 192 |
| `EXTENDS_LIST` | `JavaClassReferenceListStubSerializer` 1092 | `JavaClassReferenceListStubFactory` 1108 | `PsiReferenceListImpl` 264 |
| `PERMITS_LIST` | `JavaClassReferenceListStubSerializer` 1127 | `JavaClassReferenceListStubFactory` 1143 | `PsiReferenceListImpl` 312 |
| `IMPLEMENTS_LIST` | `JavaClassReferenceListStubSerializer` 1162 | `JavaClassReferenceListStubFactory` 1178 | `PsiReferenceListImpl` 276 |
| `THROWS_LIST` | `JavaClassReferenceListStubSerializer` 1197 | `JavaClassReferenceListStubFactory` 1213 | `PsiReferenceListImpl` 288 |
| `EXTENDS_BOUND_LIST` | `JavaClassReferenceListStubSerializer` 1232 | `JavaClassReferenceListStubFactory` 1248 | `PsiReferenceListImpl` 300 |
| `PROVIDES_WITH_LIST` | `JavaClassReferenceListStubSerializer` 1267 | `JavaClassReferenceListStubFactory` 1283 | `PsiReferenceListImpl` 324 |
| `IMPORT_STATEMENT` | `JavaImportStatementStubSerializer` 1302 | `JavaImportStatementStubFactory` 1318 | `PsiImportStatementImpl` 228 |
| `IMPORT_STATIC_STATEMENT` | `JavaImportStatementStubSerializer` 1337 | `JavaImportStatementStubFactory` 1353 | `PsiImportStaticStatementImpl` 240 |
| `IMPORT_MODULE_STATEMENT` | `JavaImportStatementStubSerializer` 1372 | `JavaImportStatementStubFactory` 1388 | `PsiImportModuleStatementImpl` 252 |

## 直接写入的 13 种键

核对全部 27 个序列化器的 `indexStub` 非桥接方法。7 个实现直接调用 `IndexSink.occurrence`，另 20 个没有写入或委托。下列偏移是各实现的 occurrence 调用位置，同一实现可以服务多个节点。键文本由 `JavaStubIndexKeys` 静态初始化确定。

| 索引名 | 实现与调用偏移 | 值和条件 |
|---|---|---|
| java.unnamed.class | JavaClassStubSerializer 42 | 隐式类有名称时写一次，结束该分支 |
| java.anonymous.baseref | 同上 81 | 其余匿名类只在 baseRef 非空时写其短名 |
| java.class.shortname | 同上 125 | 非上述两类，名称非空，且不是实现中标记的 anonymousInner |
| java.class.fqn | 同上 149 | 普通类分支有全名时写入，与短名判断分开 |
| java.method.name | JavaMethodStubSerializer 32 | 方法名非空。没有另行排除构造器 |
| java.field.name | JavaFieldStubSerializer 32 | 字段名非空，也包括由同一序列化器处理的枚举常量 |
| jvm.static.member.name | 方法和字段各 49 | 名称存在且满足下述成员判断 |
| jvm.static.member.type | 方法和字段各 67 | 同条件，取返回类型或字段类型的 `getShortTypeText` |
| java.method.parameter.types | JavaMethodStubSerializer 224 | 遍历首个参数列表，逐形参按下述规则取短名。即使方法名为空也会进入 73 的可见类型参数计算 |
| java.class.extlist | JavaClassReferenceListStubSerializer 92、149、170 | 仅 extends 或 implements，逐引用取非空且非全空白短名。extends 所属类为枚举或注解时另加 Enum 或 Annotation。permits、throws、类型上界、provides with 虽共用此类但不进此键 |
| java.annotations | JavaAnnotationStubSerializer 36 | 注解文本截断至首个左圆括号之前，取非空且非全空白短名 |
| java.record.component.name | JavaRecordComponentStubSerializer 26 | 组件名 |
| java.module.name | JavaModuleStubSerializer 24 | 模块名 |

**方法参数的短名。** `PsiNameHelper.getShortClassName` 从后向前扫描，在圆括号和尖括号内维护平衡度，遇左括号更新右边界，平衡度不大于零时以点、@ 或符合条件的空白分隔，最后去首尾空白。`JavaMethodStubSerializer` 从方法向外搜直属类型参数列表，每层先加本层声明，再检查当前成员修饰符是否为 static 并停止。类型名来自 `TypeInfo.text()` 经上述短名函数，须不属于九个基本类型名（含 void）、包装类型检查和已收集形参集合。此处 `TypeConversionUtil.isPrimitiveWrapper(String)` 查询八个 java.lang 全限定名，实际传入的是短名。所以不能由该函数名推出它会排除 Integer 这样的短名。

**静态候选。** `RecordUtil.isStaticNonPrivateMember` 在 13 查直属修饰符列表，缺失则 27 返假，38 检测 private 并优先排除，49 检查显式 static。仍未命中时还有两个入口，字段为枚举常量或直属父为接口类 stub。最后一项在 97 调 `isInterface`，同样服务于方法。`getShortTypeText` 对引用类型直接取当前层短名，数组和省略号有自己的后缀构造。

**查键的边界。** `JavaStaticMemberNameIndex` 和 `JavaStaticMemberTypeIndex` 都在调用方给的范围外包 `JavaSourceFilterScope` 且要求 PsiMember。`JavaStaticMethodNameCacheImpl.processMethodsWithName` 枚举全部键再用谓词过滤，限定范围取成员，要求方法类型，再传处理器，首次 false 退出。传入的 IdFilter 在该方法体没有参与。补全的 `StaticMemberProcessor` 另查 static、可访问性及排除设置。这说明候选可以比最终集合宽。尚无依据将补全过滤器直接套到文档、层级或检查入口。

## 谁会建子 stub

`LightStubElementFactory.shouldCreateStub` 默认 true。上述工厂中只有两个实现自行收紧。`JavaLiteralExpressionStubFactory` 要求直属父为 NAME_VALUE_PAIR，取首子文本。`JavaModifierListStubFactory` 要求直属父类型能找到序列化器，再按 `RecordUtil.packModifierList` 对各关键词掩码按位或。此前已有[树剪枝](stub-lifecycle.md)，不能单看注册表推断所有节点都被遍历。

`JavaClassStubFactory.createStub` 对匿名节点单独标记。枚举常量初始化类以常量所属类名为基类，其他匿名类从直接代码引用取 baseRef。父为 new 表达式时以直接点号标记带限定的创建表达式。具名类在文件根下按包名拼全名，在类下仅当父有全名才接短名，其他情况保留空。隐式类从根 PSI 文件名按 `JavaImplicitClassUtil.getJvmName` 忽略大小写去掉 .java 后缀。`typeForClass` 依次识别枚举常量初始化类、隐式类、匿名类和普通类。

`RecordUtil.isDeprecatedByAnnotation` 从修饰符的注解中取代码引用标识符，按 Deprecated 文本标记。JavaDoc 弃用识别排除 Markdown，先找字串再用 HIGHEST 级别 JavaDocLexer 要求 DOC_TAG_NAME 恰为 @deprecated。类还从修饰符的 VALUE_KEYWORD 得到值类位。类序列化时保留标志，普通项在类型短名等于类名时省去重复的名称，保留限定类型与 SourceFile。匿名项只另存 baseRef。反序列化时按上述类型优先级复原。

## Rivo 对照

`76d1a4b` 的 `crates/java/src/index/snapshot.rs::build` 先排除 Local，非匿名符号进 by_name，类型另按 unit.fqn 分桶，再建 sites 与 refs。项目词搜索和 classpath 还有独立候选来源。以上索引建键规则不能单独解释最终搜索结果。尤其要沿取键后的文件范围、相同类名遮蔽、真实父类验证、重载和用途过滤继续核对。
