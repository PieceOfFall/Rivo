# Lombok 对字段文档的抑制

IU-263.8311.190。[语言抑制器](suppression-dispatch.md)的 Java 注册还包括 LombokJavadocInspectionSuppressor。它可使文档检查在没有显式 noinspection 或 SuppressWarnings 时被抑制。这里只追检测，不执行修复。偏移来自各方法的 javap。

## 从问题到字段

* isSuppressedFor 在 15 要求 ID 精确等于 `JavadocDeclaration`，27 含自身查最近 PsiDocTag，42、47 取所属注释及 owner。必须为 PsiField，83 判断 Lombok 可用。getSuppressActions 给空数组。
* `return` 在 158 遍历该注释的 tags，首个名为 return 的节点必须与当前 tag 是同一对象，再在 166 问是否有处理器贡献 getter。`param` 在 184 先要求 valueElement 的文本精确等于字段名，200 还要求本 tag 是首个符合**这个值条件**的对象。第二个筛选谓词不再检查候选的标签名。208 才问 setter。其余标签不抑制。
* isLombokAvailable 先问 LombokLibraryUtil.hasLombokLibrary。默认项目或未初始化项目返回 false。断言读访问后，以 [JavaLibraryUtil](spring-library.md) 查 `org.projectlombok:lombok`。未命中时仅非 dumb 且开启 `lombok.slow.jar.detection.enabled` 才递归枚举库。每库检查取消，CLASSES 根在 JarFileSystem 且有 lombok 子项就提前停止。慢查缓存依赖 ProjectRootManager。
* 另一路是 DumbIncompleteModeUtil.isIncompleteModeWithLombokAnnotation(field)。需 registry `lombok.incomplete.mode.enabled` 打开且 IncompleteDependenciesService 的状态不完整，语言恰为 Java。对修饰列表本身可先看全名注解，此处传字段。含自身找所在类，以类为键使用项目 PSI 依赖缓存。文件须是 PsiJavaFile，导入引用文本以 lombok 开头即可。否则从当前类向外，对 PsiExtensibleClass 检查本类及其 ownFields、ownMethods 上文本以 `@lombok.` 开头的注解，还会再查文件的导入。没有类、文件类型不符或全未命中给 false。

## 贡献方法与实际生成分开

LombokContributorUtil 的两个方向均取 LombokProcessorManager.getProcessors(PsiMethod.class)。以 bySupportedClass 加全类名缓存 getAllProcessors 过滤 isSupportedClass 的结果，按列表遇真停止。复查[处理器集合](generated-members.md)的贡献方法，非默认入口依次涉及 DataProcessor、GetterProcessor、SetterProcessor、ValueProcessor、GetterFieldProcessor、SetterFieldProcessor。Data 同时贡献两者，Value 只贡献 getter。其余各贡献同名方向。以下 validate 使用新建的 ProblemProcessingSink，deepValidation 恒 false，警告和错误消息进入 BLACKHOLE，只有 markFailed 才改变 success。

### 类注解

1. ContributorHelper 要求字段有类。类已有 Getter 或 Setter 时屏蔽该方向的其他类处理器，包括本身不会产生方法的显式配置。找到处理器支持的类注解，validate 成功再问 shouldCreateGetter 或 shouldCreateSetter。
2. Getter 拒绝注解类型、接口和 record，Setter、Data、Value 还拒绝 enum。显式 Getter 和 Setter 还要求 getMethodModifier 非 null。LombokProcessorUtil 读 value，默认 PUBLIC，空或缺失为 public，MODULE、PACKAGE 为 packageLocal，NONE 和其他未映射值为 null。深校验关闭，类级 lazy 提示以及 Data、Value 的构造器和 equals 深校验均未执行。
3. GetterProcessor.shouldCreateGetter 在 22 取类内方法，25 过滤 Tolerate，30 取类访问器设置，44 进入字段判断。SetterProcessor 相应地查 setter。存在修饰列表时均拒绝 static、字段已有本方向注解、以 `$` 开头或前缀未接受，setter 还拒绝 final。私有重载以 true 起步，修饰列表缺失会跳过该组条件。
4. 对每个候选名问 PsiMethodUtil.hasSimilarMethod，getter 的调用点为 194。比较 **equalsIgnoreCase**，只考察能否接受 0 或 1 个实参，不比较返回或参数类型。可变参数允许从形参数量减一到 Integer.MAX_VALUE。

### 字段注解

1. 两种 FieldProcessor 都在 14 查字段注解，34 调自身 validate。getter 要求可见性有效。lazy 默认为 false，开启时字段须 private、final 且有初始化值。还调用 onMethod 校验。setter 先调用 onParam 校验，final 且可见性非空时拒绝，接着仍要求可见性非空。两者再依次检查现有方法和访问器前缀。这条路径没有照搬类上的 static 与美元符号过滤。
2. AbstractFieldProcessor.validateExistingMethods 无所在类时返回 true。41 在类上缓存 own 方法经空替换生成的 MethodSignatureBackedByPsiMethod 列表，依赖 PSI 全局修改计数。de.plushnikov 的 PsiClassUtil.collectClassMethodsIntern 对可扩展类取 getOwnMethods，否则从类节点过滤 PsiMethod。
3. 复制缓存，98 或 110 获得全部候选名。124 **按集合 contains 精确匹配**，150 保留形参数目相符或末参可变且能接受该个数的签名，163 去掉 Tolerate。仍有冲突则用首个签名生成提示并返回 false。两种查重在大小写和签名收集方式上都有差别。

Rust `76d1a4b` 需联系 `crates/inspect/src/style/javadoc.rs` 的声明问题与 `crates/java/src/lombok/` 的方法推导。能生成同名方法不足以判定此处是否应抑制。要保留原字段、标签对象顺序、注解来源和处理器通过条件。[命名设置和配置索引](lombok-naming.md)另列，未运行项目。
