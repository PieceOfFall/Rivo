# 方法正文从哪里来

IU-263.8311.190。REA 取 JavaDocInfoGenerator、JavaSuperTypeSearchUtil、DocumentationDelegateProvider、GrLightDocumentationDelegateProvider。抽查同一发行包 `intellij.java.impl.jar` 的 javadoc 模板以及 JavaBundle 和 CodeInsightBundle 默认资源。偏移为方法内 JVM 指令。本节追[方法文档分派](javadoc-generation.md)的正文与继承。

## 先确定本地注释

1. `JavaDocInfoGenerator.generateMethodJavaDoc` 在非 rendered 方式写 definition，在 38 以 Javadoc 位置生成签名，其间签名生成标志为真。67、70 取方法注释并交打印器 preProcess，JavaDocInfoHtmlPrinter 沿用接口默认实现，返回输入。
2. `getMethodDocComment` 在 12 判断所属类是枚举。名称 values 且无参数，56 读 EnumValues.java.template。名称 valueOf 且唯一形参的类型 equalsToText 匹配 java.lang.String，112 读 EnumValueOf.java.template。这里不检查 static、返回类型或是否为合成 PSI。两条分支优先于常规导航。模板分别带遍历示例及返回段，或按名取值说明、返回段及 IllegalArgumentException 段。loadSyntheticDocComment 从类资源按 UTF-8 解码，151 将占位类名换为所属类简单名，165 交元素工厂建注释。资源缺失给 null，IncorrectOperationException 和 IOException 记 info 后给 null，不再退到普通注释。
3. 其他在 117 进入 getDocComment。取[导航元素](classfile-navigation.md)，非 PsiJavaDocumentedElement 记 info 并给 null。53 取导航对象的注释，空且原 owner 为 PsiDocCommentOwner 且 78 能取得 modifierList 时再次导航，新的对象是 PsiDocCommentOwner 才在 119 再读。没有直接取原始二进制声明文本的回退。
4. `isEmptyDescription` 对无注释给真。遍历 description elements，删掉普通空格、LF、CR、Tab 后任一文本非空即判有描述。没有先去 HTML 或解释行内标签。因此只有 inheritDoc 也可进入 119 本地描述分支，生成 content 并开 sections 表，显式继承由传入的 provider 处理。

## 没有本地说明时的顺序

先开 sections 表。非 rendered 才尝试自动补说明。180 传入的 locator 要求有非空描述。命中且 provider 能给来源类时，按来源是否接口选择对应标题，以最短可解析名称生成来源链接，再换行。331 用该 provider 处理继承来的描述，允许其中再次继承。已命中父方法的情形不再查字段。

完全没找到时，349 查 [PropertyUtil.getFieldOfGetter](property-fields.md)，没得到字段才在 360 查 getFieldOfSetter。373 直接取该字段的注释而非调用上述方法模板分支。经 preProcess 后有描述才写来源字段标题、字段名链接和换行。490 用空 provider 输出字段描述。这里不复制字段的其他 tag，也不把字段当作父方法。

## JavaSuperTypeSearchUtil

`findInheritDocTag` 先取所属类，无所属类给 null，38 调 automaticSupertypeSearch。继承搜索针对调用方传入的一个 locator，一段命中不绑定其他段的来源。

* 24 先查委托。DocumentationDelegateProvider 依扩展顺序取第一个非空结果，调用方只接受 PsiMethod。发行包中该扩展点找到 Groovy 的 GrLightDocumentationDelegateProvider。仅非 physical 方法且 DOCUMENTATION_DELEGATE_FQN 用户数据非空白，才按当前 resolveScope 找类，再 findMethodBySignature 且不含基类。委托方法要有所属类。58 调 search$default 的掩码为 16，实际 checkClass 为真。整个委托搜索有结果就返回。
* 无结果且当前匿名类的 baseClassType 能在 53 解析时，71 从基类开始，检查基类自身。其余在 82 从当前类开始，跳过当前类自身。目标显式指定父类型时传入 PsiDocTagValue.getText，按原文比较。每次 search 新建 LinkedHashSet 作为访问集合。
* `recursivePhase` 先拒绝 java.lang.Object，再在 19 尝试加入集合，重复则返回空。需要检查自身时 43 调 matchClass。失败先在 57、82 深入直接父类。再在 96、111、125 按 implements 接 extends 的顺序拼类型列表，201 逐个 resolve 丢弃空值，291 顺序深搜取首个结果。递归调用掩码 32 把 checkClass 置真，沿用同一集合。
* 全部未命中才进 finalPhase，17 在起点的 resolveScope 查 java.lang.Object，36 单独 matchClass。父类路线中的 Object 不会抢在接口之前。
* `matchClass` 有显式名称时只接受简单名或全名精确相同的类。46 优先 findMethodBySignature(method,false)，找不到才在 72 遍历本类同名声明，129 用 MethodSignatureUtil.isSuperMethod 取第一个。181 调通用 getDocComment，184 交 locator。找到了方法但 locator 没找到这段时，继续搜索其他类。匹配后 223 返回段内容和 provider。provider 记来源类，下一次继承从**已匹配方法**重新走 findInheritDocTag。
* `generateValue` 在 753 检查 provider，768 用行内 inheritDoc 的值元素查对应段。命中则 789 按当前 Markdown 状态冲刷临时缓冲，809 用下一个 provider 递归生成。缺 provider 或没有命中不会把标签原文追加进去。

## 方法来源行与说明来源分开

generateMethodJavaDoc 在 515、522 分别请求 Specified by 和 Overrides，均限非 rendered。`generateSuperMethodsSection` 要求有所属类，当前为接口时跳过第一种。30 调 [findSuperMethods](super-search.md)，47 按父方法所属类简单名的自然次序排序。91 取每个父方法的 abstract 属性，判断见下表。没有所属类的条目在输出阶段跳过。比较器没有单独的 null 排序策略。

| 当前所属类型 | Specified by | Overrides |
|---|---|---|
| 普通类 | 抽象父方法 | 非抽象父方法 |
| 接口 | 不生成 | 抽象父方法 |

首项才开标题与段落，后续换行。方法链接标签是方法名，类链接标签是所属类简单名。311 根据父方法所属类是否接口选择消息。随后依次处理弃用、普通参数、类型形参、返回、异常、起始版本、作者与版本、API、另见和未知标签。

Rust 对照 `crates/java/src/navigation/java_doc/comment/inherit.rs` 的 Search::locate、expand、fill、signatures，`comment.rs` 的 getter_or_setter_field_doc 和 `crates/java/src/resolve/doc_parents`。Rust 以已构造的 Hierarchy、u128 访问集和显式栈取段，缓存每个节点的注释，嵌套继承有限额。IDEA 的委托、枚举模板和匿名类起点需独立核对。Rust 用 trim 判空且显式名称也 trim，IDEA 的描述判空只移除上述四种字符。这些是静态差异，未执行样例。
