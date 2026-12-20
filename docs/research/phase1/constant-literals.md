# PSI 字面量怎样得到常量

IU-263.8311.190。调用方为[常量求值器](constant-evaluation.md)。PsiLiteralExpressionImpl 先从 green stub 取类型和文本，缺 stub 则读首个节点的元素类型和父实现文本。下述偏移均按方法内 javap 指令标识。

## 数字

getValue 按 token 类型分派。true 和 false 直接返回布尔值。整数和实数先由 getCanonicalText 调 LiteralFormatUtil.removeUnderscores 去全部下划线，再在 71 用 StringUtil.toLowerCase。95、107、119、131 分别调 PsiLiteralUtil 的四种数值解析。错误的下划线位置等词法诊断另由上游处理。

* parseInteger 识别 0x、0b、其余 0 开头，依次按十六、二、八进制调用 parseDigits，宽度 32。十进制先 Long.parseLong，除了精确的正数字串 2147483648 外，要求转 int 再转 long 不变。这个例外产生 Integer.MIN_VALUE，符号由外层前缀处理。
* parseLong 去末位 L 或 l。相同的三个进制分支改用宽度 64。十进制精确的 9223372036854775808 给 Long.MIN_VALUE，其他用 Long.valueOf。
* parseDigits 拒绝空串，以每位 4、1 或 3 比特计算进制。末位以外部分先按有符号 long 解析，只有一位时该部分取 0。若与全 1 左移“目标宽度减每位比特数”的掩码相交则拒绝。最后一位用 Character.digit 验证，再左移并按位或入。这样能接受最高位为 1 的完整宽度。
* 浮点直接 Float.valueOf 或 Double.valueOf。数字入口捕获 NumberFormatException 后返回 null。字面量能取值和 Java 检查器是否报溢出分开看。

## 字符、字符串和文本块

getValue 的 35、50 分别提取普通字符串和文本块。普通字符串检查两端双引号，也识别两端的 `&quot;`。字符 token 要求长度不为 1 且末尾为单引号，去首尾后 169 调 CodeInsightUtilCore.parseStringCharacters，183 要求结果长度恰好一个 UTF-16 代码单元。其他未识别类型和 null 字面量均给 null。

1. `BasicLiteralUtil.getTextBlockLines` 要求至少 7 个代码单元且两端为三双引号。用于取值的重载要求开头三引号到首个 LF 之间只有普通空格、Tab 或换页。去开头行和末三引号，以 LF 切分并保留末尾空段。只计算缩进的其他重载有跳过首行检查的选项。
2. PsiLiteralUtil.getTextBlockText 传 preserveContent 与 ignoreLastLine 都为假。getTextBlockIndentInner 逐行用 Character.isWhitespace 计前缀。非末尾全空行改成空串并跳过，末行即使全空也参与最小值。最小值降到 0 时停止。每个非空行移除此前缀，再 trimTrailingWhitespaces，以 LF 重组。
3. 删除行尾空白时既识别普通空白也反向识别反斜杠、一个或多个 u 加四位十六进制对应的空白。找不到、解析失败或转义无效时停止。parseWhitespaceBackwards 以该转义的反斜杠计 1，前面紧接字面反斜杠才增加计数并继续 countBackSlashes，后者又允许表示反斜杠的 Unicode 序列。偶数时不删除。此阶段在解码转义之前。

## 转义

两个入口都用返回 CharSequence 的重载，sourceOffsets 传 null。没有反斜杠直接返回输入，有则以 textBlock 为真扫描。parseEscapedChar 支持两种引号、b、f、n、r、s、t。转义 LF 在该模式下消耗而不写字符。反斜杠结尾和无法处理的转义使整个解析失败。

* `parseOctalEscape` 首位 0 到 7，可再取一位，只有**第一位**不大于 3 时可取第三位。Fernflower 把条件里的局部量显示成已被第二位覆盖的 c。指令 18、19 先将初始值保存在槽 4，43 覆盖槽 0，71、73、75 明确以槽 4 对比字符 51。第二或第三位不是八进制数字时退回一位。
* Unicode 分支允许多个连续 u，要求四位、首位不是正负号，87 调 Integer.parseInt。非文本块模式拒绝解出的 CR 和 LF。若结果为反斜杠且尚未处于转义后状态，在 148 用该状态递归解析下一个符号。此状态下直接遇 u 失败，遇反斜杠且后接 u 则再解 Unicode，此时结果要么是反斜杠，要么在 161 交 parseEscapedChar 接受。普通状态下一次解出的其他 char 原样写入。
* ClsLiteralExpressionImpl.getValue 直接返回构造时保存的对象。ClsParsingUtil.psiToClsExpression 在仅用于反编译的文件上为字面量保存 null 类型和空值。普通文件保存原表达式类型及值，前缀、类对象、引用、二元表达式另有各自节点。

Rust 对照 `crates/java/src/literal.rs` 的 block_content、trailing_unicode、decode，`crates/syntax/src/integral.rs` 和 `crates/java/src/navigation/java_doc/comment/links/value.rs` 的 Value::literal。Rust 八进制额外位数也由首位决定。但 decode 最终用 String::from_utf16，单独代理项会失败。IDEA 的 char 和 String 直接使用 UTF-16 单元。部分数字表达式先由 resolver 处理，不能由 Value::literal 的十进制尝试单独判定整条求值路径。
