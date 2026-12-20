# 两类 Java 引用和限定符

构建 IU-263.8311.190。承接[引用缓存](resolve-cache.md)中的两个 `OurGenericsResolver`。以同版 JAR 提取的外部类、嵌套类和 `javap -p -c` 为准。下文的数字是各自方法内的指令偏移。静态区分“没有候选”“候选不可访问”“多个候选”和“唯一可访问”，否则符号定位、调用目标、未用导入登记和错误诊断会在取得候选时就分叉。

## 表达式先处理限定符

`PsiReferenceExpressionImpl.OurGenericsResolver.resolve` 在 48 进入 `resolveAllQualifiers`。它让一个 `JavaRecursiveElementWalkingVisitor` 从限定符向下走。内部类 `OurGenericsResolver$1` 的 `visitReferenceExpression` 在实现类匹配时于 27 调 `getCachedResults`，传表达式、包含文件的物理性、完整代码模式和多结果标志。只要返回非 null 就停止下降，空数组也算命中。否则在 38 调 `visitElement`。参数列表、lambda 和类的访问方法不向下走。

`elementFinished` 离开表达式节点时在 39 以允许防递归、完整代码模式和同一包含文件调 `resolveWithCaching`，在 42 将结果加入列表。外层即使允许不完整代码，这里仍然解析完整代码。外层在 109 用 `reachabilityFence` 保持列表可达。这样沿链从内到外解析时，前面存入软引用或弱引用缓存的值仍有强引用。此步没有把限定符的数组直接当外层引用的结果。

`PsiReferenceExpressionImpl.resolve(parentType, containingFile)` 按父节点分派。

| 父节点 | 指令及数据 |
|---|---|
| `REFERENCE_EXPRESSION` | 20 查变量。恰好一个且 36 可访问时立即返回。其他非空变量结果先保留。名字必须是 `PsiIdentifier`，否则直接返回空。96 查类，唯一但不可访问时 122 试包，只用非空包替换。类为空时 148 试包。多类时保留多类。若仍无结果且也没有暂存变量，168 用已规范化的文本 `tryClassResult`。若仍无结果但有暂存变量，返回暂存数组。 |
| `METHOD_CALL_EXPRESSION` | 208 进 `resolveToMethod`。用调用节点和包含文件构造 `MethodResolverProcessor`。`setupAndRunProcessor(processor, call, true)` 抛 `MethodProcessorSetupFailedException` 时返回空，否则在 52 取处理器结果。 |
| `METHOD_REF_EXPRESSION` | 处理的是方法引用左侧的表达式。构造引用需要名字节点，缺失则空，存在则 259 查类。其余 268 按 `REFERENCE_EXPRESSION` 再走一遍。双冒号右侧另由 `PsiMethodReferenceExpressionImpl` 处理。 |
| 其他 | 274 查变量。 |

`resolveToPackage` 在 30 以规范化文本查包。未找到时 43 还看 `isPartOfPackagePrefix`，前缀可以产生专门的候选数组。找到实际包后，如果限定符自己是引用表达式且解析目标不是包，也会在 87 一带排除。由此不能仅用文本判断整个点号链是包。

外层只有在首轮结果为空、允许不完整代码、父节点不是 `REFERENCE_EXPRESSION`、并且 `PsiUtil.isAccessedForWriting` 为假时，才以限定符模式再试。写入判定跳过括号，检查赋值左侧和前后缀增减。最后在 104 调 `JavaResolveUtil.substituteResults`。查到一个不可访问的候选不会触发这个重试。

## 代码引用用父节点选种类

`PsiJavaCodeReferenceElementImpl.getKindEnum` 先检查文件有效性。虚拟父节点沿用 `myKindWhenDummy`。下表的数字用于区分这六个分支，简写省略了枚举末尾的 `_KIND`。

| 数字 | 种类 | 来源 |
|---|---|---|
| 0 | `CLASS_NAME` | 普通类型，未限定的 new，以及报告未知父节点后的兜底。 |
| 1 | `PACKAGE_NAME` | package、exports、opens，不接受类的引用片段。 |
| 2 | `CLASS_OR_PACKAGE_NAME` | 类、参数列表、错误节点、类型片段中的类型、文档 tag、行内 tag、引用和类型 holder。文档所在 package-info 若不支持 `PACKAGE_INFO_DOC_IMPORTS` 则改为 4。 |
| 3 | `CLASS_FQ_NAME` | 普通的单项 import。 |
| 4 | `CLASS_FQ_OR_PACKAGE_NAME` | 普通按需 import、静态导入语句和静态导入引用、接受类的引用片段。 |
| 5 | `CLASS_IN_QUALIFIED_NEW` | new 表达式有角色 54 的限定符。匿名类的基类引用（角色 78）检查外层 new，匿名类中此处分派的其他引用用 2。 |

嵌套在另一个 `JAVA_CODE_REFERENCE` 下时递归问父引用，0 转 2、3 转 4，其余继承。extends、implements、permits、类型参数上界、throws、this、super、文档方法或字段引用、文档标签值、泛型实参、注解、uses、provides 和 provides-with 列表依 `isQualified` 在 2 与 0 之间选择。

### 内层查找

`resolve(kind, containingFile)` 先检查取消。

* 0 要求名字为标识符。506 构造 `ClassResolverProcessor`，515 调 `PsiScopesUtil.resolveAndWalk`，521 取结果。
* 1 在 556 按规范化文本 `findPackage`。实际包须有效，614 另处理包前缀。
* 3 拒绝空白文本，90 依 `getResolveScope` 全名查类，`updateSubstitutor` 把当前引用的类型参数放进类替换。
* 2 用 0 查类，4 用 3 查类。没有 `PsiImportStatement` 祖先，或这个 import 按需且当前引用有限定符（682、691）时，先类后包。仅一个不可访问的类时用非空的包替换，类为空时也查包。其他位于该类 import 内的情况先查包（702），包为空才查类（717）。判断的是具体的 import PSI 类型。
* 5 越过 `JavaDummyHolder` 或匿名类取得 new 表达式。限定符类型必须是 `PsiClassType`。338 调 `resolveGenericsClassInType`，目标和标识符都存在时 441 带着已有替换处理目标声明，`lastParent` 和 `place` 都用当前引用。条件不满足时返回空，父节点本身是 Java 代码引用也返回空，其他意外父节点还报告错误。

### 外层重试和全名恢复

`PsiJavaCodeReferenceElementImpl.OurGenericsResolver.resolve` 在 25 取种类。首轮空、允许不完整代码且种类不为 3 或 4 时，在 84 让变量处理器用 `resolveAndWalk(..., true)` 试一次。仍空且为 0 才以 1 试包。

120 起有独立判断。即使在完整模式，种类 0 或 2 且仍然为空时，也在 153 调 `tryClassResult(getClassNameText(), ref)`。`getClassNameText` 缓存 `PsiNameHelper.getQualifiedClassName(normalized, false)` 的结果，`clearCaches` 会清除。若限定符为 Java 引用且 `ResolveClassUtil.resolveClass` 能确定其为类，停止恢复，避免将成员当作独立全名。否则按引用的解析范围 `findClass`，以空替换构造候选。`ResolveClassUtil` 对限定 new 查限定符类的内部类，其他标识符经类处理器只接受唯一结果。

162 调 `JavaResolveUtil.substituteResults`。该方法只在第一项是类时才遍历候选。泛型类的引用若处于解构模式的相应位置且没有显式类型参数，会进入 `PatternInference.inferPatternGenerics`。普通候选保留上下文，在包装后的 `getSubstitutor` 中将引用的类型参数合入原替换，不能在查名字之前一次性套用。

## 共用的声明遍历

`PsiScopesUtil.resolveAndWalk` 的普通重载把 `incompleteCode` 设为 false。名字节点缺失时返回 true，不产生候选。该布尔值控制遍历是否可继续。没有限定符则 `treeWalkUp`，有限定符则分两条路径。

1. 表达式或类型节点取到类型后，在 160 或 190 进入 `processTypeDeclarations`。数组按当前位置语言级别取得数组类，若有类型形参则将第一个绑定为组件类型。交集逐项递归，析取取最小上界。捕获通配符经 `convertToTypeParameter` 用当前位置范围修正上界，重复去掉捕获，数组保留，其他情况走 `InferenceSession.createTypeParameterTypeWithUpperBound`。普通类型用 `PsiUtil.resolveGenericsClassInType`，将对应替换传给目标类的声明处理。
2. 只有类型为 null 且限定符也是 Java 引用时，才在 216 调 `advancedResolve(incompleteCode)`。变量用 261 替换变量类型，方法用 340 替换返回类型。两者都要求替换后是类类型，分别在 304、383 合并 `resolveGenerics` 返回的替换。变量支路 311 直接跳到 450。方法支路还会在 422 向所得目标类合入限定符引用的显式类型参数。若原始目标本身是类，则在 441 发 `START_STATIC`。最后有目标才在 472 用带替换的初态处理声明，`lastParent` 为目标，`place` 为被解析引用。

`treeWalkUp` 让起始节点同时作首层 scope 与 prevParent。在 57 取名字提示，91 起逐层查取消。类作用域在 103 发 `SET_CURRENT_FILE_CONTEXT`，120 调当前层 `processDeclarations(state, prevParent, entrance)`，返回 false 立即停止。到最大作用域也结束。其他层先在 144 发 `EXIT_LEVEL`，再在 155 发 `CHANGE_LEVEL`。一般在 187 取 `getContext()`，`PsiClassImpl` 在 179 用带名字的 `getContext(name)`。有存根和名字时后者可沿父存根越过中间节点，有同名局部类时恢复真实父链，到方法、类或文件边界取对应 PSI。到文件层时接[导入解析](import-scope.md)。

## 与 Rivo 交接

对照基线 `76d1a4b` 下 `crates/java/src/resolve/mod.rs::resolve_inner`、`qualified.rs::qualified_type`、`types/qualification.rs::lookup_name`、`recovery.rs`、`call_target.rs` 和 `dispatch.rs`。Rivo 从 lookup 类别、裸值、接收者、调用、字段和类型恢复构造 `Resolved`，其中有 `def`、`recovered`、`ty`、`ambiguous`。检查差异要在投影为单个定义前保留候选数组、可访问性、静态上下文、替换来源、是否允许不完整代码和当前父节点。仅有最终定义无法说明暂存变量、包前缀、无候选与不可访问哪个分支生效。

本页核到分派和声明遍历接口。词法块的停止条件、类成员缓存、访问权限、重载冲突、泛型推断、工程范围的实际查类提供器仍分别需要向下追踪。没有根据候选可达性推算任何工程中的命中次数。
