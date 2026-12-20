# 片段指令怎样改变可见内容

IU-263.8311.190，承接 [JavaDoc 片段](javadoc-snippet.md)。偏移按 SnippetMarkup 每个方法单独计。JavaDocInfoGenerator 在展示时调用 fromElement，不以其他工具的片段查找结果为条件。

## 预处理和缓存

fromElement 只接受 PsiFile 或 PsiSnippetDocTagBody，其他抛 IllegalArgumentException。按元素缓存，失效依赖为元素自身。文件用 getText，在每个 LF 后断开，前一行保留 LF，最后总加剩余部分，即使为空。标签体遍历直接子节点，只取 DOC_COMMENT_DATA 及其父内相对范围。空白包含 LF 且上个片段尚未以 LF 结束时给上个内容加一个 LF，保留其原范围。其余符合换行条件的空白第一次只清 first，之后用该空白的 getTextRange 添加单个 LF。

每段经 parseLine 扁平化。构造器按 StartRegion 和位置操作的非空区域名记首次节点，另用 BitSet 标出所有 PlainText 的半开区间。getRegionRange 用访问过程中收集到的文本范围做 union。isTextPart 从查询起点找首个置位，要求严格小于终点。hasMarkup 只在实际访问到 PlainText 且活动操作非空时为真，错误节点本身不使它变真。

## 一行中的指令

1. 用 Matcher.find 在末尾找注释引导符。接受双斜线、井号、小写 rem、大写 REM 和单引号。接可选空白及 @ 开始的 start、end、highlight、replace、link 之一，再允许一个空白和至少一个字符的尾部。未匹配则保留原行。命中后指令串 stripTrailing，若末字符是冒号就删除并记录。原代码片段取引导符之前加一个 LF，范围只取原前缀。
2. 从指令串起点逐项取允许的标签名和后续空白。不从当前位置开始匹配则产生 tag.expected，停止本行。属性从当前位置连续匹配单词键及可选赋值。值按单引号内、双引号内、非空白串的顺序取，未写值为空串。未知键或重复键分别记错误，保留首个合法属性。629 调 validateAndAddTag。
3. start 需要 region，end 可选 region。highlight、replace、link 都允许 region、substring 和 regex。highlight 还允许 type，默认 highlighted，可选 bold、italic。replace 要求 replacement。link 要求 target，允许 type 为 link 或 linkplain，默认 link。类型比较用枚举名 Locale.ROOT 小写与输入原值逐字比较，错误记录后用默认。必需属性按键是否存在判断，空字符串和缺失分开。
4. 缺两个选择器就 WholeLine，两个都有在 regex 处记冲突并返回空选择器。substring 取原值，regex 用 Pattern.compile，PatternSyntaxException 产生错误，消息 CRLF 统一为 LF。选择器或必需项缺失无法生成位置操作、但存在 region 时仍生成 StartRegion。
5. 656 检查原代码部分，空白非空串改成原行末的零长度空节点。无末尾冒号，且代码内容为空或指令并非全为 EndRegion 时，730 将文本放在所有指令节点**之后**。其他在 742 插到最前。因此行末带冒号将效果推到后续文本，纯结束指令可让同一行前面的代码留在区域内。错误节点也影响全为 EndRegion 的判断。

## 访问状态

`visitSnippet(region, preprocess, visitor)` 新建 com.intellij.util.containers.Stack 和 LinkedHashMap。StartRegion 压名字，无名 end 在非空时弹栈并删除相应活动项。具名 end 用 157 的 remove(Object) 删除第一个同名项，再删除该键全部操作。这个 Stack 继承 ArrayList，pop 则移除末项。位置操作有区域名也会入栈，不论有无名称均在 222、232 追加到对应键的列表。

* 只在未指定目标或栈包含目标时发送正文和错误。273 先处理公共缩进，286 按键首次插入顺序再按键内列表展平。非预处理调用 311 直接发正文。预处理时先以非预处理访问找到区域中非 blank 内容的最小前导 Character.isWhitespace 数量，遇 LF 停，未找到取 0。逐条移除不超过该数量的前缀，范围起点相应右移，终点不变。
* 每次遇到 PlainText 后都在 318、328 将活动的 WholeLine 替换改成空替换，再在 336 删除 null 键。即使本行不属于被请求区域也执行。空文本节点同样触发。区域键仍在，后续行可继续被整行清空。
* 预处理入口 300 先 processReplacements。按是否为 Replace 分组，保留组内顺序。正则临时去掉末尾一个 LF，在 188 用 StringUtil.newBombedCharSequence 包装，196 Matcher.replaceAll。限制参数 1000 毫秒，BombedCharSequence 每 1024 次检查一次时间。取消或栈溢出在 247 报正则过于复杂，索引或参数错误在 303 报替换错误，继续恢复原末尾 LF。substring 在 357 用 String.replace，全行替换直接改成 replacement。387 用原范围、新文本和其余操作发给访问器。

## 传给 JavaDocInfoGenerator

各个高亮和链接依次在**上一个操作产生的文本**中重新定位。WholeLine 只去掉末尾一个 LF，Regex 对当前整个字符串重复 find。Substring.ranges 在 55 至 60 取下一位置为命中起点加子串长度再加一，故可能跳过相邻命中。这里和 String.replace 路径不同。BOLD、ITALIC 包 b 或 i 标签，HIGHLIGHTED 用全局 TEXT_SEARCH_RESULT_ATTRIBUTES。链接把 target 原串交 printLink，LINKPLAIN 传真。访问到错误时把消息包在方括号中按未解析链接打印，再附 LF。无活动标记路径的默认 visitError 为空操作。

Rust 对照 `crates/java/src/navigation/java_doc/comment/markup/snippet/directives.rs`。其 late 条件用指令串 starts_with 检查 end，活动操作按索引向量排列。当前使用 match_indices 处理字面子串，正则引擎和预算也有差异。高亮可能在最终转换中消失，仍可能改变后续选择器看到的中间文本。
