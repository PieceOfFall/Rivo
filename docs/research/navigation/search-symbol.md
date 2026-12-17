# 从搜索请求到文件位置

本页针对 IntelliJ IDEA 2026.3.1，构建 IU-263.8311.190 的无头 MCP。以下偏移均为 JVM 方法的字节码位置（BCI），只能用于相同的类文件。索引生成、打分和作用域的先后顺序会影响结果，不能只按最后的展示文字重排。

## 请求和服务

1. `SearchToolset.search_symbol` 先用 Kotlin `isBlank` 检查 `q`。空白查询返回 `Search query is empty`。传给下层的查询保留开头和结尾的空白。默认 `paths=null`、`include_external=false`、`limit=1000`。
2. 上报活动后，在 `Analysis_utilKt.checkIndexingInProgress` 内执行搜索。`SearchSymbolSupportKt.searchSymbols` 从应用取得 `SymbolSearchEngine` 服务，在 BCI 298 调用服务。当前实现委托到 `chooseByNameSearchSymbols`。外层在收到索引状态提示时优先使用该提示，并保留内部返回的项目和 `more`。
3. `SearchToolsetKt.normalizeLimit` 拒绝零和负数，正数上限 5,000。以生效后的值 `L` 计数。协议层对非法参数类型的拒绝发生在这些步骤之前。

## 两次过滤路径

`buildPathScope` 按请求顺序处理模式。`normalizePattern` 修剪两端，跳过空项，首字符 `!` 表示排除。只有感叹号和空白会触发 `Exclude pattern is empty`。有效模式的处理顺序如下。

* `normalizeGlobPattern` 转为系统无关的路径写法，反复去除开头的 `./`。结尾的斜线触发递归目录匹配，去掉末尾的斜线后追加 `/**`，空前缀使用 `**`。不含斜线的模式加上 `**/`。这一步在检查目录是否存在之前。
* `normalizePathPattern` 分离第一个 glob 字符之前的静态前缀。在项目目录下解析相对前缀，绝对前缀直接规范化。前缀指向项目外时失败。把合法前缀转回相对路径，再接回剩余模式。`expandDirectoryPatternIfNeeded` 对无 glob、在项目内、实际存在的目录追加 `/**`。
* `GlobUtilKt.getPathMatcher(pattern, false)` 建立匹配器。存在有效模式但没有包含项时补入 `**/*`。匹配条件是至少一个包含项通过，且所有排除项均未通过。包含模式的共同目录能解析到现有目录时，`resolveDirectoryFilter` 尝试缩小搜索范围。

第一处过滤在模型查找之前。如果共同目录能刷新成虚拟文件，用它建立递归 `directoryScope`。否则根据 `include_external` 选择 `allScope` 或 `projectScope`。有路径约束时再套上 `PathFilteredGlobalSearchScope`，先检查基础作用域，再检查虚拟文件对应的路径。

第二处过滤在取得最终导航文件之后。`matchesPathScope` 在没有路径约束时直接通过。有约束时，路径须能转换成 NIO 路径。相对路径直接交给匹配器，绝对路径必须落在项目根下，再转成相对路径。二者可能处理不同的文件，例如索引命中编译类，而导航指向源码附件。

## 类模型和符号模型

`SearchSymbolSupportKt$chooseByNameSearchSymbols$timedOut$1$1.invokeSuspend` 先执行 `GotoClassModel2`，仍可继续时才执行 `GotoSymbolModel2`。每次通过 `McpChooseByNameViewModel` 生成完整模式和局部模式，转换后为空白则跳过。详见[模型与候选](choose-by-name.md)。

这里有三种容易混用的数量。视图的 `maximumListSize` 为 `min(5 × L, 5000)`。在这条调用路径中，`FindSymbolParameters` 的内部默认限制为 `Integer.MAX_VALUE`。实际停止条件在结果消费者中，两个模型共用一个保留插入顺序的 `SearchItem` 集合。`analyze_calls` 另有独立的 [500 项窗口](call-target.md)。

| 消费者 `invokeSuspend$lambda$2$0$0` 偏移 | 动作 |
|---:|---|
| 46 | 先把候选转换为位置。失败时继续消费 |
| 60 | 把位置加入有序集合 |
| 66、71 | 比较集合大小和 `L`。不足时继续 |
| 81 | 达到上限，通知提供器停止 |

达到上限立即停止，不多取一条来判断是否仍有结果。`more` 为真表示搜索超时、达到上限或提供器提前停止，三者任一成立。已有的部分结果保留。`SearchToolsetKt.searchTimeout` 优先使用项目内的超时覆盖值，默认 10,000 毫秒。`search_symbol` 的四个业务入参没有 `timeout`。超时在内部产生固定的 10 秒提示。

`checkIndexingInProgress` 在搜索前后各读一次 `DumbService.isDumb`。只要有一次为真，外层就写入索引提示。此处没有等待项目变成可查询状态的循环，也没有同时把 `more` 强制改成真。若仅在两次采样之间短暂进入索引状态，这两次读取都可能观察不到。

## 映射到源码

`mapNavigationItem` 的 JVM 指令包含 `typeSwitch`。Vineflower 在此处未生成完整的高级语言控制流，以下顺序由 CFR 和原始指令交叉核对。

1. BCI 28 优先取 `PsiElement`，BCI 39 尝试 `PsiElementNavigationItem.getTargetElement`。没有 PSI 时在 BCI 57 走 `mapNonPsiNavigationItem`。通过 `McpNavigationItemMapper` 扩展点取第一个非空位置，检查路径，把提供器给出的各个非空坐标分别加一。无位置则舍弃。
2. 有 PSI 时在 BCI 65 执行 `resolveNavigationAnchor`。先用 `EditSourceUtil.getNavigatableOriginalElement`，为空回退至输入。再取原始元素的导航元素，缺失时沿用原始元素。将二者交给 `TargetElementUtil.getGotoDeclarationTarget`，缺失时沿用导航元素。
3. 在 `resolveNavigationAnchor` 内 BCI 43 取得描述符。是 `OpenFileDescriptor` 且文件有效时用其文件和偏移。否则在 BCI 101 取声明目标的虚拟文件，验证有效性，并用目标的 `textOffset`。找不到锚点时丢弃候选，不再尝试非 PSI 映射。
4. BCI 83 用 `Fs_utilKt.relativizeIfPossible` 生成路径，93 拒绝空白，106 检查路径范围，118 生成片段，197 构造 `SearchItem`。二进制文件或没有文档时只保留路径。
5. 如果锚点元素属于同一个文件，且元素范围结束位置没有越过文档末尾，则取完整的元素范围。否则空文档取 `[0, 0)`，非空文档把偏移限制到第一个和最后一个 UTF-16 单元之间，取长度为一的范围。`buildSearchSnippet` 分别计算起点和终点的行与列。四个数值从 1 开始，终点不包含在范围内。
6. `SearchItem.equals` 比较路径和四个可空坐标。不同索引、重载和提供器最后落到同一位置时只保留一次。只有文件路径的多项也会折叠。相同文本位于不同范围时仍有多条结果。

## Java 声明范围

`mapNavigationItem` 使用的范围来自 Java 语法树。以下记录针对项目语言级别 8，源码与可导航到的源码附件都要经过这一步。可复核的[接口测试](../../../crates/engine/tests/workspace/search/ranges.rs)包含 26 个声明。Rust 索引分别保存展示范围、名称位置和编辑范围。新增展示范围规则后，旧语法缓存需要重建。

* `DeclarationParser.parseFieldOrLocalVariable` 在 BCI 223 结束逗号前的字段，227 消费逗号，270 从下一个标识符重新开启标记。最后一个字段在 304 消费分号，450 关闭。只有第一个字段含修饰符和共享的类型。初始化表达式内的逗号不在这一层处理。
* `JavaParserUtil.done` 在 63 设置两侧的绑定器。`WhiteSpaceAndCommentSetHolder` 对类、字段、枚举项、方法、注解方法和类初始化器设置两侧绑定。普通注释是行注释与 C 风格块注释，空的 `/**/` 也算普通注释。
* `PrecedingWhitespacesAndCommentsBinder.getEdgePosition` 先查文档注释。语言级别 8 下，126 优先返回传统 Javadoc，未找到才在 175 返回 Markdown 文档。连续的 `///` 行由词法器组合。普通注释从右向左检查，245 对空白计行，超过一个换行就中断。316 结合行首、流起点和空导入列表处理注释起点。`StringUtilKmp.getLineBreakCount` 把 CRLF 计作一个换行。
* `TrailingWhitespacesAndCommentsBinder.getEdgePosition` 从左向右取紧随声明的普通注释。空白中出现换行或遇到其他类型就结束。跨行块注释作为一个词法单元处理。字段、方法后面的行尾注释可以改变终点，不能仅用分号或最后一个右花括号定位。

## 可复核的例子

* `link.Single` 到达位置映射四次，但集合中只有一项。只按名字去重将丢失重载，只按 PSI 去重又会保留重复位置。
* `link.Sub` 限额为 1 时立即返回 `more=true`，提高限额后只保留同一条记录时 `more` 可以省略。客户端不能据此断言一定有第二页。
* 在由 54 个长方法组成的 `scores.Criteria` 中，98 个 `x` 接大写 `B` 得到 24 个位置，99 个 `x` 接 `B` 得到 3 个位置。输入在平台内还会被加上通配符。见[名称匹配](matcher.md)。
