# 从 BaseInspection 到实际访问器

IU-263.8311.190。[检查分派表](inspection-dispatch.md)中 642 项的 visitor2 声明者为 com.siyeh.ig.BaseInspection。其中 JAVA 有 641 项，PackageDotHtmlMayBePackageInfo 的语言为 HTML。此文件按完整类名定位，以免和其他插件的同名基类混淆。

## 第一层条件

[创建访问器](local-execution.md)还会先调用 isAvailableForFile。进入 BaseInspection 最终的双参 buildVisitor 后，10 从 holder 取文件，21 在断言开启时要求物理文件，39 调虚方法 shouldInspect。false 则 45 取 EMPTY_VISITOR 并返回，不会继续初始化。true 才在 59 调无参 buildVisitor，67、73、79 依次注入 ProblemsHolder、onTheFly、当前 inspection。LocalInspectionsPass 给 InspectionRunner 的 isOnTheFly 为 true，批量 lint_files 复用这条检查链，不能从工具名推定传 false。

下表由逐个核实 shouldInspect(PsiFile) 的方法所有者和跳转方向得到。612 条沿用基类直接 true。其余 30 条如下。

| 进入条件 | 短名 |
|---|---|
| PsiUtil.getLanguageLevel(file) 至少 JDK_1_5 | AutoBoxing、AutoUnboxing、BigDecimalLegacyMethod、BoxingBoxedValue、CachedNumberConstructorCall、CollectionsFieldAccessReplaceableByMethodCall、HtmlTagCanBeJavadocTag、IndexOfReplaceableByContains、StringBufferReplaceableByStringBuilder、UnnecessaryBoxing、UnnecessaryUnboxing |
| FileTypeUtils.isInServerPageFile 为假 | ClassNameDiffersFromFileName、ClassWithoutConstructor、DesignForExtension、EmptyFinallyBlock、EmptySynchronizedStatement、EmptyTryBlock、JavaLangImport、OnDemandImport、SamePackageImport、SingleClassImport、StaticImport、UnnecessaryContinue、UnnecessaryReturn |
| 先排除 ServerPageFile，再要求 JavaFeature.NESTMATES 不可用 | PrivateMemberAccessBetweenOuterAndInnerClass |
| JavaTemplateCodeInsightSupport 的每项 allowsEmptyStatementInspection(file) 都为真，空列表也为真 | EmptyStatementBody |
| 文件名精确等于 package-info.java | PackageInfoWithoutPackage |
| 语言级别低于 JDK_11 | SystemRunFinalizersOnExit |
| onlyReportSwitchExpressions 为假，或 ENHANCED_SWITCH 可用。字段初始值 true | UnnecessaryDefault |
| LanguageUtil.isInTemplateLanguageFile 为假 | UnnecessarySemicolon |

FileTypeUtils 由 PsiUtilCore.getTemplateLanguageFile 找元素所在文件，TemplateLanguageUtil.getBaseFile 用 viewProvider.getPsi(baseLanguage)，再判断 PSI 是否 ServerPageFile。LanguageUtil 则直接判断 viewProvider 的 baseLanguage 是否 TemplateLanguage。两者对缺文件都返回 false。JavaTemplateCodeInsightSupport 的静态 XML 未发现 provider，动态列表仍按全部允许来判断。

PsiUtil.isAvailable 先问 JavaFeature.isAssumed。该线程局部集合初始为空，临时追加特性后 finally 恢复。否则检查 isSufficient，再看 canBeCustomized，为真才可能询问 LanguageFeatureProvider 的第一个确定结果，缺文件或全为 UNSURE 返回 true。NESTMATES、ENHANCED_SWITCH 本版分别从 11、14 起，构造器掩码 4 令 canBeCustomized=false，未附加废弃预览级别。PsiUtil.getLanguageLevel 对目录问 JavaDirectoryService，非物理文件优先导航目标中的 PsiFile，Java 文件用自己的级别，其他先沿有效 context 递归，无效 context 抛 PsiInvalidElementAccessException，余下问 PsiResolveHelper.getEffectiveLanguageLevel，无 helper 才回退 HIGHEST。

## 由无参工厂查到报告调用

[642 行逐项定位](gadgets.tsv)按完整 JVM 描述符向上查到实际实现。每项都复核过工厂只有一条 new、一条对应构造器调用和一条 areturn，实际有 632 个工厂方法、631 个访问器类，再查到 4 个中间父类。每个访问器类按同版 REA 清单核对归档、原始摘要、反编译结果和 javap 指令。642 项按行展开得到 880 个非私有实例 visit 方法位置、1,000 个名字以 register 或 report 起始的直接调用位置，复用代码在每个使用它的声明下重复计数。

* shortName 可与[注册表](inspection-dispatch.tsv)连接。shouldInspect、factory 分别是文件条件和无参工厂声明类。initOffset 是工厂内调用构造器的字节偏移，visitor、visitorJar 和 visitorSHA256 定位该构造器对应的类。
* visitorAncestors 从直接父类列到 BaseInspectionVisitor 之前。visits 按方法名和描述符保留派生类优先的 visit 方法，遇中间父类注明所属类。registrationCalls 按 `方法@偏移=被调方法` 列访问器和中间父类方法体的对应调用，含帮助方法。`-` 表示无条目。这些是静态位置，调用方名字相同仍要核对参数和分支。表中包含可能未走到的父类代码和帮助方法，不包含其他类中间接发出的报告。
* messageOwner、onTheFlyOnlyOwner、fixesOwner、fixOwner 分别是 buildErrorString、buildQuickFixesOnlyForOnTheFlyErrors、buildFixes、buildFix 的方法所有者。它们与 visitor 可以不同。基础位置规则见[报告锚点](gadgets-reporting.md)。

ConnectionResource、RecordStoreResource、ChannelResource、HibernateResource、IOResource、JDBCResource、JNDIResource、SocketResource 共用 ResourceInspection.ResourceVisitor。AutoCloseableResource 有自己的访问器，还覆写 visitMethodReferenceExpression。UseOfAWTPeerClass 和 UseOfJDBCDriverClass 共用 UseOfConcreteInheritorVisitor，构造器收到的类型名分别为 java.awt.peer.ComponentPeer 和 java.sql.Driver。UnnecessarySuperQualifier 的工厂传 ignoreClarification，ClassCanBeRecord 传转换策略、是否建议改访问器名和忽略注解集合。

`crates/inspect/src/lib.rs` 中注册规则和 `crates/inspect/src/profile.rs` 中保存选项是两个环节。表格能核对到方法入口及直接登记调用，不能替代每个方法内部的数据依赖、否定条件和委托链。
