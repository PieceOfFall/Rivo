# 类文件的语义树与文本镜像

IU-263.8311.190，核对 `JavaPlugin.xml`、Kotlin 的 `analysis-api-impl-base.xml`、前端和反编译插件描述符以及它们引用的同版类。方法内位置为 JVM 字节码偏移。上游见[文件视图](file-views.md)和[源码创建](java-psi-creation.md)。对符号、调用和诊断要分别保存声明所有者、可导航的源码和可计算偏移的文本。

## 三个调用位置

`ClassFileDecompilers.find` 对静态扩展表调 `findFirstSafe`，先判断要求的类型，再调 `accepts(file)`。非单测环境中，扩展变更通知 `BinaryFileTypeDecompilers`。

| 需求 | 实际约束 | 得到的对象 |
|---|---|---|
| CLASS 文件视图 | `ClassFileViewProviderFactory.createFileViewProvider` 只找 `Full`，把文件、管理器和事件开关原样传给选中的工厂 | 普通 Java 由 `ClsDecompilerImpl` 创建 `ClassFileViewProvider` |
| 二进制索引 | `ClassFileStubBuilder` 外层过滤器允许全部，选子构造器时在输入内容预加载提示下找 `Full`。构建时再设该提示，调子构造器的 `buildFileStub` | 外层 stub 版本 32，子版本为实现类名与版本号的组合，缺省标识 `default`。空构造器或捕获 `ClsFormatException` 时返回空 |
| 文档文本 | `ClassFileDecompiler.decompile` 找 `Decompiler`，既能选 Full 又能选 Light | `ClsDecompilerImpl` 特判走 `ClsFileImpl.decompile`，其他 Full 用默认工程创建物理视图取内容，Light 调 `getText`，捕获 `CannotDecompileException` 后退回内部文本 |

六个注册项的条件如下。

* `KotlinClassFileDecompiler`、`KotlinBuiltInDecompiler`、`KotlinKlibMetadataDecompiler` 都声明 first。后两者由 `KotlinMetadataDecompiler.accepts` 调各自 stub 构造器的 `isSupported`，视图还要经 `hasStub`。第一个由 `ClsKotlinBinaryClassCache.isKotlinJvmCompiledFile` 先查扩展名，再查同时间戳软引用、有 ID 的文件布尔属性，最后尝试读 Kotlin 二进制信息。普通 JVM class 扩展名本身不能确定 Java 归属。
* 对 Kotlin JVM，视图构造用 `ClsClassFinder.isKotlinInternalCompiledFile` 并明确传 `NON_INTERNAL` 的多文件分片策略。`KotlinClsStubBuilder` 版本 295，对内部文件用默认策略，再排除路径含 `!/META-INF/versions/` 的项。元数据不兼容有专门的文件 stub，多文件外观用分片列表合成。不能从 Java 类的路径规则推断 Kotlin 分支。
* `ClsDecompilerImpl` 是 last 的 `clsStubBuilder`，Full，接受全部，子版本 71，调 `ClsFileImpl.buildFileStub`。空结果且文件名无美元符号会记录日志。split 描述符另有 last 的 `FrontendDummyJavaDecompiler`，接受全部，子版本 0，返回空 stub。其文件视图依赖前端的 class 信息，不能把 dummy 套用到本地后端。
* `IdeaDecompiler` 为 Light，顺序 last 且排在 `clsStubBuilder` 之前，接受全部。`getText` 非单测且尚无接受声明的记录时直接用内部文本。其他情况先取出挂在文件上的 Future，结果为空才现场反编译。它的顺序只影响允许 Light 的调用。

## 哪些 class 文件能独立建树

`ClassFileViewProvider` 的基础语言固定为 Java。`createFile` 在 34、43 检查不属于库类且属于源码，此时 61 返回二进制 PSI。其余文件在 63 排除内部类，对独立文件建 `ClsFileImpl`。遇到 Exception 记日志后与内部类一样返回空。复制视图关闭事件。

`isInnerClass(file, reader)` 先在 23 从无扩展名的倒数第二位向前找最后一个 `$`，下标必须大于 0，否则 32 直接为假。37 查文件上的 `IS_INNER_CLASS`，55 可返回缓存的真或假。未提供 reader 就从文件读取字节，I/O 失败包装为运行时异常。89 取 JVM 内名，113 执行 ASM visitor，标志 7。收到 `visitOuterClass` 或收到针对当前内名的 `visitInnerClass` 才置真，128 写回。旧的 byte 数组重载仍传空 reader。名字中含美元符号只会触发第二层检查。

`ClsFileImpl.buildFileStub` 以原始字节建 reader，29 再做内部类检查。内部名为 `module-info` 且 ACC_MODULE 位存在才按模块处理。85 从字节 6 的 major 取 SDK 版本，`ClsParsingUtil` 要求至少 44，按 major 减 44 查 `JavaSdkVersion` 的序号，超出表则为空。表到 28，对应 JDK_X。已知级别至少 11 且字节 4 的 minor 是 65535 才改为预览级别，缺少预览枚举退到 HIGHEST。`ClsFileImpl.getLanguageLevel` 若无 Java stub 级别也返回 HIGHEST。

* 模块在 187 用 `ModuleStubBuildingVisitor` 和它的属性集，ASM 标志 4。普通类在 242 用 `StubBuildingVisitor`、空属性集、标志 261，传当前文件、reader、文件名、外层访问位 0 和内部类查找策略。两支都要求 visitor 有结果。普通分支遇 `OutOfOrderInnerClassException` 仅记跟踪后返回空。取消原样上抛，其余 Throwable 包含路径后包装为 `ClsFormatException`。
* 内部类策略在当前文件所在目录找“当前无后缀文件名 + 美元符号 + 内部名 + .class”，读字节另建 reader。找不到、读取发生 IOException 返回空。它没有去另一个同名包根寻找子类。
* `getClasses` 从 stub 取声明，包声明按元素类型取子 stub，模块只从 Java 文件 stub 取。`processDeclarations` 先发 SET_DECLARATION_HOLDER，提示允许 CLASS 时才按数组顺序执行，首次 false 即停止。

## 缓存、错误和偏移

1. `getStubTree` 要求读权限。先解软引用。33 可直接返回，默认工程 67 用 `StubTreeLoader.build(null, …)`，其余 78 调 `readOrBuild`。空树在 130、根未实现 `PsiClassHolderFileStub` 在 202 改为只含 `corrupted_class_file` 包声明的已编译 Java 文件 stub。进锁后再查，243 可复用并发结果。259 关联 PSI，再发布软引用。
2. `getText`、`getTextLength` 读取文档。内部 `decompile` 用默认工程和反编译标记，在阻塞读操作中 `appendMirrorText`，写内部标头、模块或包与首个类，`package-info` 不输出普通类体。`ClassFileViewProvider.findElementAt/findReferenceAt` 取得 compiled PSI 时先调 `getDecompiledPsiFile`，即 `getMirror`。从文档定位的节点与从 stub 遍历的对象要保留关联。
3. `getMirror` 软引用未命中时可取消地上锁，二次检查并验证树加载权限。取首类名或文件基名拼 Java 文件名，96 取文档的不可变序列，166 用 Java 语言以 `false,false,true` 创建 PSI，设置强制语言级别。启用共享源码时复制视图上下文。确保语法树已解析后，在不可取消区间中映射并链接文档。
4. `setFileMirror` 要求 Java 文件。模块独立映射。单个 `package-info` 且镜像中无类则映射包和注解。其他情况对损坏包、含连字符的包跳过常规映射，否则关联包和类。无效镜像报错，非内部文本可将异常归属到 Light 插件。随后设置原件和软引用。`isContentsLoaded` 取决于镜像缓存，已有 stub 不能推出镜像存在。
5. `onContentReload` 要求写权限。先在 stub 锁下清引用和根的 PSI，再在镜像锁下清文档链接和镜像。文件系统属性键、索引版本、stub 与镜像的失效边界各不相同。

## Rivo 和待查边界

`76d1a4b` 的 `crates/classpath/src/classfile/owner.rs` 按 InnerClasses 顺序在声明归档中追子项并记录方法访问次数，`classfile/annotations.rs` 读 SourceFile。`catalog.rs` 对 META-INF 与 module-info 的预过滤先于后续的类访问。二进制树、源码和展示层不能只按简单类名合并。仍要核实索引读回条件、成员构造规则、动态扩展和镜像细部。以上来自静态代码，未断言某工程已使用某个插件或分支。

## Kotlin 分派条件补充

`ClsClassFinder.isKotlinInternalCompiledFile` 检查取消、有效性及 Kotlin 二进制标志，再走 Java 的内部类判断。异常先排除需要重抛的平台异常，其他异常记日志并返假。内部类、本地类、SYNTHETIC_CLASS 与 UNKNOWN 返回真。缺失头信息或 CLASS、FILE_FACADE、MULTIFILE_CLASS 返回假。MULTIFILE_CLASS_PART 服从显式策略或 FROM_STACK 的线程局部值。默认 true，`allowMultifileClassPart` 临时置 false，finally 恢复。因此同一分片可有文件视图且不建独立 stub。`findMultifileClassParts` 在同目录按分片列表取末级名称，读取成功的分片依次追加。

`KotlinMetadataStubBuilder.isSupported` 比较默认后缀或文件类型，二者命中其一即可。BuiltIn 对应 `KotlinBuiltInFileType`，Klib 对应 `KlibMetaFileType`。`hasStub` 还要求有效文件和元数据。Klib 的覆盖方法从 `KlibLoadingMetadataCache` 查询包片段。Java 与 Kotlin 的文件根、行为和索引版本需要按最终选中的 Full 区分。
