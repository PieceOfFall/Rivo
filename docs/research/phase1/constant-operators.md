# 常量求值器的表达式与运算

IU-263.8311.190。承接[常量入口和缓存](constant-evaluation.md)。以下在 ConstantExpressionVisitor 内核查，偏移取同版类的 javap。文档入口关闭溢出异常，检查器可以另行指定。空值贯穿各分支表示得不到结果。

## 从子表达式取值

* 字面量调用 getValue，字符串加入局部 Interner。括号取内部已存值。条件表达式在 15、26、37 依次消费真分支、假分支和条件。43 和 47 要求两边都非空，条件为 Boolean 才在 72 取选中一边。没有对结果做额外数字提升。
* 多元表达式在 9 调 PsiUtilCore.hasErrorElementChild，只查直接子节点。32 先取首项，非空才在 47 取操作符。逐项在 73 取右值，空值中断。99 调 compute，失败停止，成功的结果作为下一轮左值。结束时字符串在 148 归入局部 Interner。逻辑运算到达 compute 前也要求两个子结果均已取得。
* 类对象访问取操作数类型。PsiClassReferenceType 可解析时，用解析到的类和原类型实参重建类型。其他情况保留原类型。方法调用、引用和递归由[上一层](constant-evaluation.md)说明。
* 强转在 24 消费操作数。有值且目标存在，目标为 PsiPrimitiveType 或 java.lang.String 时才在 81 经 ConstantExpressionUtil 进入 TypeConversionUtil.computeCastTo。空输入或空目标直接失败。String 到 String 和 Boolean 到 boolean 原样返回。其余 50 以对象实际类查八种包装类对应基本类型，同类型原样返回。71 对目标去捕获、必要时拆箱，再在 79 转换。Character 在 cast 的 20、23 变成 Integer，非数值失败。目标序号 1 到 7 依次用 Number 的 byteValue、shortValue、intValue 后转 char、intValue、longValue、floatValue、doubleValue。其他序号失败。

## 前缀和二元运算

visitPrefixExpression 要求非空操作数。44 的负号、229 的正号、268 的按位取反均先把 Character 转为 Integer。负号按 Double、Float、Long、其他 Number 的顺序取负。正号保留 Number 本身。取反要求整数，Long 返回 long，其余为 int。344 的逻辑非只取 Boolean。

下表左列为 `compute` 内判断操作符时读取常量的位置。涉及 Character 的数值运算先调 charValue 再 Integer.valueOf。例如加法的 72、75 和 90、93。Fernflower 有些位置只显式显示 Character 强转，需以指令确认。

| 位置 | 条件和结果 |
|---|---|
| 4 加，372 减，945 乘，1211 除，1486 余 | 加法任一边为 String 时先分别转文本再拼接。其他数字运算要求两个 Number，依任一是 Double、Float、Long、其余的优先级选择精度。关闭溢出异常时，整数除数为零给 null，浮点用 JVM 运算 |
| 689 逻辑与，785 逻辑或 | 两个布尔正常计算。两项非空、只有一项是布尔时，与可由任一 false 得 false，或可由任一 true 得 true。其余失败 |
| 881 至 902 大小关系，920、927 相等与不等 | 前四项走 compareNumbers。两个字符串或两个布尔的相等性用 equals，否则仍走数值。Character 转 int。任一 NaN 仅对不等为真。浮点按小于、相等两步比较，正负零相等。整数用 Integer.compare 或 Long.compare |
| 1794 左移，1982 右移，2093 无符号右移 | 要求两边整数。仅左操作数是 Long 才用 long，否则用 int，距离按 JVM 移位规则截取低 6 或 5 位 |
| 2204 与，2368 或，2532 异或 | 整数对任一为 Long 就用 long，其余 int。两个布尔也允许。混合其他类型失败 |

字符串拼接的 computeValueToString 单独处理 PsiType。数组用 class 加空格及 ClassUtil.getClassObjectPresentation，内部先擦除再访问，数组每维前缀左方括号，基础类型取二进制名，类用 L 包住 JVM 名并以分号收尾，保留包名中的点。类无法解析时该访问器返回空串，Optional 链为空时退到 getPresentableText。非数组按 PsiUtil.resolveClassInType 判可解析的类、接口或未知，分别加 class、interface 或无前缀，再接 canonical text。其他对象直接 toString。

## 开启溢出异常时

* 前缀负号的 int 或 long 最小值仅对非字面量操作数抛错。加法比较两操作数同号且结果异号，减法把右值非负判定改为右值小于零。乘法在两操作数都非零时，用 long 检查结果除右值能否还原左值，再检查三者符号的异或。左移在 1913、1975 用同一检查，乘数取 2 的有效移位数次幂，先 Math.pow 再转 long。
* 整数除法与取余都检查除零及最小值除负一。取余还在数字分派前对除数 doubleValue 等于零抛错，覆盖浮点零。浮点数检查只在操作数均非无穷、结果为无穷时抛错。异常类型为 ConstantEvaluationOverflowException，保留当前表达式。

Rust 对照 `crates/java/src/navigation/java_doc/comment/links/value.rs` 及 `value/numeric.rs`。当前三元分支也要求真、假均有值，整数移位符的宽度由左侧决定。字符串拼接用 plain，Type 生成带 PsiType 前缀的文本，不能直接替代 IDEA 的 computeValueToString。Rust 数值结果另有 char 标量限制，拼接有 65536 字节预算，当前值标签路径没有上述检查器可选的异常开关。
