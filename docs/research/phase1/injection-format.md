# Java 的格式字符串怎么变成多个宿主范围

IU-263.8311.190。JavaFormatInjector 是独立的 MultiHostInjector。下游复用[声明处理](injection-java-context.md)和[操作数展开](injection-operands.md)，对每次注册前的 InjectionInfo 列表做二次拆分。

## 入口和实参

必须同时是 PsiLiteralExpression 和 PsiLanguageInjectionHost。enclosingCall 仅接受两种直接父子关系。一是字面量作为引用的限定表达式，引用恰为方法调用的 methodExpression。二是字面量位于 PsiExpressionList，列表父级为方法调用。isStringFormatCall 在 25、35 比较名字 format 或 formatted，44 解析方法，78 比较声明类全名 java.lang.String。仅按方法名匹配会引入其他类。

formatArguments 在 35 调 FormatDecode.FormatArgument.extract，两个附加名单为空，allowNotConstant=true。参数列表缺失失败。

* 59 匹配实例方法 String.formatted(Object...)，格式表达式取限定表达式，后续实参从 0 开始。
* 102 常规 FormatUtils.isFormatCall 的内置名为 format、printf，内置类为 Console、PrintWriter、PrintStream、Formatter、String。外层已做 String 和方法名过滤。132 取第一个 ExpressionUtils.hasStringType 的实参，没有则失败。有则下标加一作为首个待替换参数，允许前面有 Locale。上述两条路径都在 162 检查格式表达式是 java.lang.String，169 的 true 跳过常量检查。
* 常规识别失败会在 109 尝试 fromPrintFormatAnnotation。要求非空参数列表、方法能解析、至少两个形参、末项为 Object 数组、倒数第二个为 String 且 AnnotationUtil.isAnnotated 命中 org.intellij.lang.annotations.PrintFormat（掩码 2）。调用实参数量必须覆盖此位置，返回该表达式和下一项索引。

回到 formatArguments，所得格式表达式必须和当前 literal **同一节点**。66 读首个待替换参数下标，0 至实参数量含两端时 88 复制剩余实参，越界用空数组。null 直接终止注入，空数组仍可拆格式串。

## 规则和执行

从临时注册表取注入语言，有可解析的临时语言才取临时支持，否则取 java。构建 InjectionProcessor，considerCalls=true，唯一操作数为 literal。这里直接 processInjections，没有普通拼接处理器的临时语言捷径。匿名子类仅重写 processInjection，沿用基类恒真的 areThereInjectionsWithName。由此可以继续越过调用去找接受其结果的声明。

processInjection 在列表非空时 22 调 splitFormatInjection。返回 null 就保留原列表。返回非空在 33 clear、44 addAll，57 把原 unparsable 与拆分状态按位或，90 调 InjectorUtils.registerInjection。回调传临时标志、不可解析标志、支持及可编辑设置。94 以更新后首项宿主和语言构造返回对。这里直接改变传入列表，调用方分文件及仅引用路径传 Collections.singletonList。若该列表进入非空拆分分支，可在 clear 遇到不可修改列表异常。此为静态条件，尚未确认具体规则能到达该组合。

## 解析格式标记

首段给语言 ID 和总前缀，最后一段给总后缀。每个 InjectionInfo 先从宿主**原文**按范围截取，154 调 FormatDecode.getFormatSpecifiers。它使用 Matcher.find 搜索百分号后依次可选的数字加美元符号、标志集合（减号、#、加号、空格、0、逗号、左括号、小于号）、宽度、点和数字精度、t 或 T，末尾为 ASCII 字母或百分号。此入口不调用完整的格式合法性验证器。未匹配的文本留在原段。

| 匹配顺序 | 值和下标 |
|---|---|
| conversion 为小写 n 或百分号 | 分别替换为 LF 或一个百分号，下标 -1，不推进隐式计数 |
| 有显式位置 | 去掉末尾美元符号，Integer.parseInt 后减一。成功则设为可复用位置，不推进隐式计数。NumberFormatException 使整次 getFormatSpecifiers 返回 null |
| 标志含小于号 | 使用上一个可复用位置。当前范围没有先前位置时 204 直接继续查找，不生成此标记，也不会从原文中删去它 |
| 其余 | 取当前隐式下标，209 自增一，并允许复用 |

隐式计数从 0 开始，每个范围结束时 371 传给下一范围。允许复用的标志和前一位置则每个范围重置。格式解析返回 null 时 169 复制**整份原列表**并标记不可解析，舍弃之前的局部拆分。整份列表从未产生标记则返回 null，沿用原列表和原状态。

## 生成片段

标记带固定替代文本时直接使用，其他按零基下标取参数。越界填 `missingValue` 并标记不可解析。范围内 84 调 SubstitutedExpressionEvaluationHelper.computeExpression，传配置的两个选项和新的不可求值列表。null 同样填 `missingValue`，此时的不可解析位只由不可求值列表是否非空决定。

每个标记生成从前一终点至当前标记起点的范围，坐标加回原范围起点。标记文本被替代值放入这段的**后缀**。每个原范围在 360 再加一段直至原终点，无替代值。首尾及连续标记形成的零长度段也保留。仅整个列表的第一片带总前缀，仅最后一片无替代值时用总后缀，其余空后缀。501 为每段创建 dynamic=true 的语言包装，再交给[注册器](concatenation-registration.md)。

Rust 对照 `76d1a4b` 的 `crates/java/src/resolve/injected.rs` 中 Offsets 与 `crates/java/src/navigation/java_doc/comment/links/value.rs`。后者格式化文档中的常量，输入与此处声明驱动的 String.format 注入不同。尚未看到上述格式参数拆段注册链。
