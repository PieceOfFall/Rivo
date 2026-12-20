# 行内引用、成员匹配与文档片段

IU-263.8311.190 的 JavaDocUtil、PsiDocMethodOrFieldRef、FilterScopeProcessor、JavaDocFragmentAnchorCacheKt、JavaDocFragmentCacheService，REA 和 JVM 方法内偏移复核。适用于[链接打印](javadoc-links.md)前的文本引用解析。HTML 路径和行内引用有各自的查找规则。

## 从文本取作用域

`JavaDocUtil.findReferenceTarget` 三参数重载默认返回目标的导航元素，JavaDocInfoGenerator.generateLink 明确传 false。四参数版本 24 断言非空上下文有效，46 总把上下文换成其导航元素。此处的转换不受返回值开关控制。

1. 带斜杠且以斜杠结束，91 对去掉尾斜杠的文本在 allScope 取首个[模块](java-module-lookup.md)，成功直接返回。否则当首个斜杠之后还有字符，去掉它及其前缀。
2. 没有井号时 172 查类，失败再按原名查包。findClassFromRef 先经 PsiResolveHelperImpl.resolveReferencedClass 用上下文 createReferenceFromText，再把临时引用和所属文件交 ResolveClassUtil.resolveClass。IncorrectOperationException 给 null。接着试 projectScope 精确全名，仍空且不带点且有上下文时，按文件所在目录取包，在项目范围从 findClassByShortName 取首个。包直接返回。
3. 上步未成功也进入成员查找。按首个井号切出类名并 trim，没井号时类名为空。空名在 223 从上下文本身开始找最近 PsiClass，非空 238 按上述类规则找。含连续两个井号走 261 的片段，其他在 275 查成员。未命中 293 沿**外层类**重试，直至没有外层。findReference 在有井号且返回类对象与当前类不是同一对象时丢弃该候选。最后才按开关换成目标的导航元素。

## 成员解析

* `findReferencedMember` 无左括号时 36 查字段，55 查内部类，均含继承。71 取 getAllMethods 第一个同名方法，仍失败且文本就是类名则给类本身。没有按实参排序。
* 有左括号取前缀 trim，找末个右括号，缺右括号给 null。括号内去首尾空白并删全部星号，204 用逗号 StringTokenizer 切分，214 按 token 总数分配类型数组。每个 trim 后查 `[ ]+[^ ^\[^\]]`，首次命中就截到匹配起点之前。291 用当前上下文独立 createTypeFromText。IncorrectOperationException 记 info 后继续，只有成功才递增写索引，可能留末尾空槽。这里不平衡泛型尖括号。
* 345 以名称、该数组、空类型形参、空替换器和名称等于类名的构造标志创建签名。无上下文 368 用 findMethodsByName 含继承。有上下文 356 执行 `PsiDocMethodOrFieldRef.getAllMethods`，调用类的 [processDeclarations](class-members.md)，初始 ResolveState，lastParent 为空，place 为上下文。FilterScopeProcessor 记录声明持有者，过滤器只接受方法，接口额外排除无所属类和 Object 声明。此次没有下游 processor，直接追加元素，不保存传入替换器。
* 382 调 findMethods。结果空时只有零参数且同类名才返回类。其余情况取首个方法。右括号之后若有井号，461 把后文 parseInt 成索引，471 只判断是否小于形参数量。越过末尾仍返回方法。负数越界与非数字解析异常在此方法没有兜底。

`PsiDocMethodOrFieldRef.findMethods` 在 41 按直接父类和当前类求一个共享替换器，无父类用 EMPTY。51 复制输入列表保留顺序，63 建排除集合。已排除的元素直接跳过。异名排除。同名且请求有签名，160 检查是否存在带类型实参的 PsiClassType，存在则 180 比[完整签名](method-signatures.md)，否则 196 比擦除签名。比较失败也排除。**检查过的候选即便刚被排除**，仍在 218 至 231 把其[层次签名](method-hierarchy.md)的直接 superSignatures 对应方法放入同一个排除集合。243 最后统一删除。因此父方法更早入列也可能被后来元素去掉。

## 连续井号与缓存

JavaDocFragmentAnchorCacheKt 取 JavaDocFragmentCacheService。getAnchors 在 29 用传入 PsiClass 缓存，计算函数 1 对 ClsClassImpl 尝试[导航到源码类](classfile-navigation.md)，导航结果非类时保留原对象。9 建 LinkedHashSet，25 取类自身注释，41 和 104 依次取本类每个方法、字段的注释。180 依赖 PsiModificationTracker.MODIFICATION_COUNT。JavaDocFragmentData 按名字和偏移共同判等，同名异址保留顺序。

每条非空注释先取正文 id，再追加有值的 systemProperty 行内标签。正文先按大小写敏感的 ` id=` 或 ` ID=` 筛整条注释，再以不区分大小写的 `<[a-zA-Z0-9\-]*[^>] id=["']?([^"'> ]+)["']?[^>]*>` 提取非空白的第一个捕获组，偏移为注释 textOffset 加匹配组起点。属性标签取值元素文本，偏移取标签 textOffset。`findFragmentOwner` 在 34 查集合，71 精确比较两个井号后全部文字。首个命中 91 从可能的源码文件取偏移处元素，向上找到文档注释，118 取 owner。注释或 owner 缺失立即失败，外层可再换类。

## 没有显式标签时

`getLabelText` 在 7 再查一次目标，禁用结果导航转换，IndexNotReadyException 记 debug。上下文是 PsiDocFragmentRef 则照写引用。未解析只移除一个开头井号，其余井号改点。无井号且目标为类才在 86 求短名，有井号且目标为类则所有井号改点。方法或字段带所属类时 194 计算成员标签，其他情况保留原文。

* getShortestClassName 从名字起，缺失用字面 null，逐层加上物理且非局部非匿名的外类名。无全名直接给该串。能在上下文解析到等价元素则用短名。否则仅在全名长度等于短名长度加 `java.lang.` 长度时尝试去该前缀，剩余情况给全名。
* 有类前缀，214 用默认导航转换重新解析，260 与从上下文到文件之前的每个父节点用 equals 比较，命中省去前缀。其余 295 对类名递归求标签并加点。无前缀只留成员。
* 成员带左括号且以右括号结尾才重写形参。逗号切分后以首个左方括号和空格的较早者切类型名，递归求标签，原样接上剩余字符。逗号两边跟上下文文件的代码样式。

Rust 对照 `crates/java/src/navigation/java_doc/comment/links.rs` 的 class_ref、link_label、find_doc_target、binary_member 及 `crates/java/src/resolve/doc_links.rs` 的 doc_class、doc_members。源码显示分支也单独按逗号切分并排除隐藏方法。Rust 去模块前缀取末个斜杠，未命中时 trim_start_matches 清除全部开头井号，当前显示链未见同构的按类片段缓存。二进制父类与源码分开遍历，顺序和失败传播仍需分开核对。
