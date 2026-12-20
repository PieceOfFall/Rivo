# Java 常量的两种请求

IU-263.8311.190。JavaDoc 的[初始化器和值标签](javadoc-initializers.md)、[颜色预览](javadoc-declarations.md)及 Java 检查都会遇到常量。判断表达式是否符合常量条件和求取值使用不同访问器。以下偏移按各方法内计。

## 结构判断

PsiUtil.isConstantExpression 先过滤 null。JavaPsiFacadeImpl.isConstantExpression 在 13 新建 IsConstantExpressionVisitor，19 accept，25 读取布尔值。此处不要求先求出对象。

* 普通表达式设假，字面量只按文本是否为 null，类对象访问为真。括号有内部表达式才递归。强转要求有操作数、操作数通过、有目标类型且是基本类型或 String。前缀在操作数通过后只准正负号、按位取反和逻辑非。
* 多元表达式逐项访问，任一假立即停。类型已知时还须为基本类型或 String。条件表达式要求两个分支齐全，按条件、真分支、假分支依次检查，失败停止。
* 引用有限定符时只接受引用表达式。解析到变量后查本次访问器的 varIsConst。命中用当前状态和记忆值做与。首次遇枚举常量记真。其他先写假阻止循环，要求 final，取 PsiFieldImpl.getDetachedInitializer 后递归并记结果。这个方法没有求值器的逐级类限定符验证。

## 求值入口和缓存

JavaPsiFacadeImpl 持有 PsiConstantEvaluationHelperImpl。单参数 computeConstantExpression 默认不抛溢出异常。null 直接返回，其他按 LanguageConstantExpressionEvaluator.INSTANCE.forLanguage 查找，未找到也返回 null。发行包中 intellij.java.psi.impl.xml 的 JAVA 绑定 PsiExpressionEvaluator，Groovy 和 Kotlin 各自另有实现。Java 实现只接受 PsiExpression，转到 JavaConstantExpressionEvaluator。computeExpression 重载还传入 AuxEvaluator。值标签走 Java 求值器的直接入口。

1. 四参数 computeConstantExpression 在 17 对[字面量](constant-literals.md)直接 getValue，其他表达式新建访问器。对 PsiCompiledElement 不进行普通递归。若是前缀，59 取操作数，缺失返回 null，80 先 handle 操作数，94 存值。103 再 handle 本体。不能推定所有编译节点都已完整遍历了子树。
2. 非编译节点 110 accept，118 读缓存，128 将 NO_VALUE 转回 null。默认按项目和是否抛溢出分别用两把 CachedValue 键，内部是并发弱键表，键为表达式，依赖 PsiModificationTracker.MODIFICATION_COUNT。外部评价器提供时改查其 getCacheMap，仍传溢出标志。
3. JavaRecursiveElementWalkingVisitor 经 PsiWalkingState、WalkingState 访问。elementStarted 请求下潜，next 先试首子，离开时 elementFinished 后再访问兄弟或回溯，根也收到完成回调。对于表达式，visitElement 在 26 查缓存，命中时 59 交给局部访问器并跳过下潜。elementFinished 在 21 再查，未命中才在 34 handle、44 cache。已命中则在 67 存入局部访问器。cache 用 ObjectUtils.NULL 代表空值，24 调 ConcurrencyUtil.cacheOrGet。
4. ConstantExpressionVisitor.handle 先清 myResult，再 accept 当前元素，将结果按元素存入本次 HashMap。父节点 getStoredValue 用 remove 消费。此局部表允许 null，和项目级空值哨兵不同。字符串有本次求值的 Interner。具体表达式见[运算分支](constant-operators.md)。

## 引用到字段

`ConstantExpressionVisitor.visitReferenceExpression` 从当前限定表达式逐级向外。每一级必须为引用，39 解析，遇包终止限定符检查，否则要求类。82 解析当前引用，要求 PsiVariable。114 发现循环就返回 null。保存原集合，按需建集合并于 158 加变量，190 只对非枚举常量的 PsiVariableEx 求值。未得到结果且有 AuxEvaluator 才在 223 调辅助逻辑。正常与异常出口 237、258 均删除当前变量并恢复原集合。普通方法调用也只有传入辅助评价器才求值。

| 实现 | 求值前条件 | 取值和失效 |
|---|---|---|
| PsiFieldImpl | 先检查 final，24 进入 JavaResolveCache | 按 isPhysical 选择并发弱键表，键是变量。包含空值哨兵。未命中由 OurConstValueComputer 调 _computeConstantValue，要求基本类型或 String。25 取分离的初始化器，36 查[提供器的信任判断](initializer-trust.md)，47 求值后按声明类型转换 |
| PsiLocalVariableImpl | final，基本类型或 String | 直接取初始化器，无则空。传原 visitedVars 和变量类型给 PsiConstantEvaluationHelperImpl.computeCastTo |
| ClsFieldImpl | final | Float、Double 的两种无穷及 NaN 按拥有类全名和字段名给出。Byte、Character、Double、Float、Integer、Long、Short、Boolean、Void 的 TYPE 返回对应 PsiType。其他取编译初始化器再转换 |

源码字段的 getDetachedInitializer 在无 green stub 时回读 PSI。存根文本为空给 null，未保存或超长标志回读真实初始化器，其他用字段上下文解析并将 LightVirtualFile 设为只读。JavaResolveCache 在物理 PSI 改变前清物理表，所有 PSI 改变前都清非物理表，见[缓存](resolve-cache.md)。PsiConstantEvaluationHelperImpl.computeCastTo 对变量内部初始化器再次调用 Java 求值器，保留 visitedVars，溢出参数固定为假。

Rust 对照 `crates/java/src/navigation/java_doc/comment/links/value.rs` 的 Evaluation。字段和表达式均有 32 层限制，文档入口预算 256，字段使用 visited，部分路径先走 constant_int。当前字段和嵌套引用有分层判定。二进制字段走 library 或调用者给的查表函数。表达式缓存、字段缓存、循环路径以及结构判断的消费者需要分开比对。
