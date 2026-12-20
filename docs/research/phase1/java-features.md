# Java 特性如何影响访问、解析和诊断

IU-263.8311.190。沿 JavaFeature、其 12 个覆写子类、LanguageLevel 和 PsiUtil.isAvailable 回查。消费者包括 Java 解析器、[Java 错误检查](java-dispatch.md)和[局部工具选择](local-gates.md)。[特性与语言级别表](java-features.tsv)保留 JavaFeature 类初始化时每次 putstatic 的字节偏移、构造参数和静态推导结果。

## 如何读表

* 每一列 JDK_* 表示该语言级别作为 useSiteLevel 传给 isSufficient 时能否通过，1 为真。先从同版 javap 的类初始化指令读出 88 个枚举对象及其参数、37 个级别的声明顺序。按方法内跳转、字段读取、集合包含和枚举比较推导各格。再从反编译结果独立提取构造器实参、过期集合，按下述条件逐格复核，共 3,256 格相同。没有执行 IDEA、样例项目或测试。该表没有代入用户项目的具体 SDK、临时假定特性、语言提供器和文件有效性。
* LanguageLevel.isAtLeast、isLessThan 用 compareTo，顺序为声明顺序。JDK_1_3 到 JDK_16 只有普通项，17 到 27 各自普通项后紧跟 PREVIEW，其后还有 JDK_X。HIGHEST 为 JDK_27。JDK_X 的 feature 为 28，预览标志为真。17 至 20 的预览项走特殊构造器，既是预览也标不支持。普通构造器看名字是否以 _PREVIEW 或 _X 结尾，isUnsupported 为假。
* getPreviewLevel 对预览级别返回自身，普通项尝试拼接后缀取枚举，找不到返回 null。getNonPreviewLevel 对非预览和 JDK_X 返回自身，其他按 feature 在普通版本表取，缺失抛 IllegalArgumentException。
* minimum 取构造时的 minimumLevel。standard 对应 getStandardLevel，基类在最低级别为预览时给 null，表中用 `-` 表示。有专门覆写时另取其值。limited 只有 STRING_TEMPLATES 为真。obsolete 是构造时额外允许的不支持预览级别，传入未标不支持的级别会抛错。override 标记覆写 isSufficient 的项。

## 决策顺序

JavaFeature.isSufficient 在 5 比较 minimum，不够时先在 12 要求 isUnsupported，再在 23 要求位于 obsolete 集合。通过上述一条路径后，35 若 minimum 是预览，42 还要求 useSiteLevel 也为预览。只比较整数版本无法区分同一大版本的两个级别。PATTERNS_IN_SWITCH 补 17–20 的预览，PATTERN_GUARDS_AND_RECORD_PATTERNS、VIRTUAL_THREADS、FOREIGN_FUNCTIONS 补 19 和 20 的预览，RECORD_PATTERNS_IN_FOR_EACH 以 JDK_X 为最低且补 20 的预览。

| 覆写项 | 可用条件 |
|---|---|
| STRING_TEMPLATES | 基类通过且低于 23，只有 21 和 22 的预览。 |
| UNNAMED_PATTERNS_AND_VARIABLES | 22 起普通判断，另接受 21 的预览。 |
| STRUCTURED_CONCURRENCY_TASK_SCOPE_CONSTRUCTORS | 基类通过且低于 25，只有 21–24 的预览。该类未另将 isLimited 改为 true。 |
| IMPLICIT_CLASSES、INSTANCE_MAIN_METHOD | 25 起，另接受 21–24 的预览。 |
| IMPLICIT_CLASS_NAME_OUT_OF_SCOPE、INHERITED_STATIC_MAIN_METHOD | 25 起，另接受 22–24 的预览。 |
| STATEMENTS_BEFORE_SUPER | 以 22 预览为最低的基类条件，或至少 25。 |
| IMPLICIT_IMPORT_IN_IMPLICIT_CLASSES、MODULE_IMPORT_DECLARATIONS | 25 起，另接受 23 和 24 的预览。 |
| PACKAGE_IMPORTS_SHADOW_MODULE_IMPORTS | 基类条件、至少 25、等于 24 预览三者取或。 |
| TRANSITIVE_DEPENDENCY_ON_JAVA_BASE | 25 起或 24 预览。 |

PsiUtil.isAvailable 的顺序在[文件条件](gadgets-visitors.md)中说明。先问线程局部 ASSUMED_FEATURES，再问本表。通过后只有 MULTI_CATCH、STREAM_OPTIONAL、ADVANCED_COLLECTIONS_API、THREAD_LOCAL_WITH_INITIAL 的 customizable 为真。同版 XML 中未定位到 com.intellij.java.languageFeatureProvider 的静态实现，仍保留扩展中首个非 UNSURE 结果的判断。

Rust `crates/inspect/src/style/objects_equals.rs` 的 check_ternary 使用 Option<u16>，仅在已知级别小于 7 时退出。对应的 OBJECTS_CLASS 最低为 7，仍要核对 None 的来源。依赖预览、废弃项或临时假定的其他调用不能借这一例推广。
