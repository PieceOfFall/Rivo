# Java 检查怎样找到抑制源

IU-263.8311.190。JavaInspectionSuppressor 和 SuppressManagerImpl 委托 JavaSuppressionUtil。这里使用[分派](suppression-dispatch.md)传入的一个具体 ID 和一个 PSI 元素。位置是各方法内部的字节码偏移。

## 找到第一个生效的来源

getElementToolSuppressedIn 对 PsiFile 直接给 null。其他位置进 ReadAction.compute，在 lambda$getElementToolSuppressedIn$0 依次尝试以下来源。返回的是注释或注解所在的 PSI，后续还有祖先判断。

1. 5 调 SuppressionUtil.getStatementToolSuppressedIn。44 含自身找最近的 PsiStatement，56 从语句向前只跳过空白。紧邻的前一兄弟须是 PsiComment。88 对整段注释 matches，97 只取第一组，101 检查目标 ID。该重载使用 `//\s*noinspection\s+([a-zA-Z_0-9.-]+(\s*,\s*[a-zA-Z_0-9.-]+)*)\s*\w*.*`。尾随说明没有进入第一组。这里不试另一个带 `//file:` 的模式，也不继续向外找下一层语句。命中返回注释。
2. 31 含自身找最近的 PsiVariable 或 PsiJavaDocumentedElement。是 PsiModifierListOwner 且 50 取不到修饰列表时，74 严格向上重新找这两类一次。若得到变量，94 先问其注解。这使有文档的变量也可能先命中注解。
3. 取上一步的 documented 元素，非空且不属于此类才在 135 从它含自身向上找。155 跳过连续的类型参数，174 查 getElementMemberSuppressedIn。落空后仍有 192 从 container 严格向上找 documented 元素，再在 208 调同一方法的路径。
4. getElementMemberSuppressedIn 内，34 检查本级文档，58 查本级修饰所有者的注解。71 开始逐层向上找 documented，每层 84 文档先、110 注解后。均未命中才在 136 找所在 PsiJavaFile，151 取目录，168 用 JavaDirectoryService 查包，184 查包上的 Generated 类注解。文件、目录或包不可用即无此来源。

## 如何判断 ID

* SuppressionUtil.isInspectionToolIdMentioned 在 19 把 `"[, ]"` 交给 StringUtil.tokenize。StringTokenizer 把左方括号、逗号、空格、右方括号各当一个分隔符。52 每段执行 String.trim，60 具体 ID 区分大小写，70 对 ALL 忽略大小写。制表符在段内不自动拆成两个 ID。
* getDocCommentToolSuppressedIn 取 owner 的 docComment。缺失且父节点为 PsiDeclarationStatement 时才跳到整个声明前，跳过白字符再取紧邻的 PsiDocComment。只查第一个名为 noinspection 的块标签。逐个 dataElement 以其文本调用上述判断，命中返回整个 docComment。
* getAnnotationMemberSuppressedIn 在 19 读 modifierList，26 从其父 owner 用 [AnnotationUtil.findAnnotation](annotation-lookup.md) 定位 `java.lang.SuppressWarnings`。缺列表、父类型不对或注解不存在给空集合。87 在注解上用 CachedValuesManager 缓存，依赖 PsiModificationTracker.MODIFICATION_COUNT。
* 取值重载在 15 读属性数组，空则返回空。42 **只读第一个属性的值**，47 arrayAttributeValues 展开单值或数组，55 mapNotNull。字面量在 21 读 getValue，只收 String。引用在 60 resolve 成 PsiVariableEx 后，89 以新 HashSet 调 [computeConstantValue](constant-evaluation.md)，同样只收 String。注解内直接出现的二元拼接表达式不进这两个分支，引用到的变量可经常量求值产生字符串。
* 63 对每个取出的字符串再检查 ID。命中时 83 重新找 SuppressWarnings 返回注解。否则 99 以 skipExternal=false 查 `javax.annotation.Generated`、`javax.annotation.processing.Generated`、`jakarta.annotation.Generated`，不再按具体 ID 限制。包路径也用此集合。

## 从声明反查

getSuppressedInspectionIdsIn 读取当前位置写了什么。行注释返回第一组 trim，documented 元素只查自身文档的第一个 noinspection 标签，将各 dataElement 直接依次拼接，不补查声明前注释。至 modifier owner 才经 JavaFeature.ANNOTATIONS 可用性过滤，并以逗号拼接非空的属性值集合，空返回 null。此处未把 Generated 转换成写出的 ID。

JavaInspectionSuppressor.isSuppressionFor 用问题位置和给定 ID 重新查出生效的 PSI，再问 `PsiTreeUtil.isAncestor(elementWithSuppression, scope, false)`。getHighlightingRange 对非注释再找 SuppressManager 的来源。来源起点减当前元素起点为非负时，要求父实现的范围非 null，右移此差。注释、找不到来源或差值为负时，优先使用名称标识符相对元素的范围，否则走父实现。由此可以区分内外层重复的抑制及其标注位置。

## Rust 对照

`76d1a4b` 的 `crates/inspect/src/suppression/statements.rs` 以语法树种类模拟语句，另判 switch、构造调用、局部声明和裸块。line_ids 顺序消费逗号列表，语句与 declarations.rs 均调用 suppression.rs 的 java_ids。另一个 contains 按逗号、空格和制表符拆分，不能混用。

annotations.rs 的 Values.attributes 同样取首项及数组，Values.string 按声明缓存解析出的常量。collect 先看当前文本是否含 SuppressWarnings 或 Generated，再从符号与参数注解推 owner 区间。三种 Generated 转 all。Scopes.collect 的文档遍历略过 Local，整段取第一个块标签值，查询按字节范围求覆盖。包注解、外部注解、声明前补查、分段文本和命中源身份仍须独立对照。这里未运行样本。
