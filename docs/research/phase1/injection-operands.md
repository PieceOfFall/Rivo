# 从 Java 表达式生成注入片段

IU-263.8311.190。承接[注入声明](injection-java-context.md)。InjectionProcessor.processInjectionWithContext 偏移 1 按[语言 ID](concatenation-registration.md)查语言，失败返回空。只有 `!isSingleFile() && getValuePattern() 非空` 时 separateFiles 为真。把当前 myUnparsable 放入新的 Ref，71 调 ContextComputationProcessor.collectOperands。该 Ref 的变动随本批传递。

## 操作数与求值

先放非空前缀，取所有操作数的共同父节点并要求非空，再从 getTopLevelInjectionTarget 开始递归，最后放非空后缀。相邻的纯文本项立即合并。共同父节点可使递归看到原操作数之外的条件或模板结构。

* 括号、强转剥掉外层。条件表达式标记不可完整解析，顺序为真分支、单个空格、假分支。加法逐个展开，+= 先标记再展开左右。模板展开全部 children。
* 字符串或字符字面量、PsiFragment 直接保留节点。其他表达式求值，null 写 `missingValue`，其他用 String.valueOf。不可求值集合非空才据此标记。其余节点原样保留并标记。
* SubstitutedExpressionEvaluationHelper 用工程 JavaPsiFacade 的常量求值服务和 Configuration.getInstance()。每次建单独的 ConcurrentHashMap，AuxEvaluator.getCacheMap 两种 overflow 参数共用此表，外层传 overflow=false。普通路径的 DFA 和是否保留不可求值项来自 helper 配置。格式串参数显式传工程配置的两个选项。
* 在匿名 AuxEvaluator 中，方法调用 38 解析方法引用，返回类型存在且非 void 时 88 试取替代值。引用 118 解析后对 PsiModifierListOwner 在 142 试同样步骤。calcSubstituted 用配置中的 Subst 名称集合调用 AnnotationUtil.findAnnotation，取 value 属性的字符串常量。查不到时变量按下表取候选，290 依次递归求值，**首个非 null 即返回**。

| DfaOption | 变量取值 |
|---|---|
| RESOLVE，默认 | 233 只使用存在的初始化式 |
| OFF | 不从变量收集值。先前的替代注解仍可用 |
| ASSIGNMENTS | 192 调 DfaPsiUtil.getVariableAssignmentsInFile(variable,true,place)，按文件查字面量赋值 |
| DFA | 213 调 DfaUtil.getVariableValues，按控制流查到达当前位置的定义 |

辅助求值仍无值时 313 先将表达式加入不可求值列表。关闭保留选项则返回 null。开启时，334 若 double 可从已解析类型赋值，341 返回 Integer 1，否则递归走树，跳过整个 PsiExpressionList，按顺序用点连接 PsiIdentifier 文本。即便给出了替代值，本次不可求值记录仍存在。

### 两种赋值路径

ASSIGNMENTS 取本类内最外代码块或 lambda 表达式体作为判断范围，到成员、文件或 lambda 停。查询则用变量所在**整个文件**的 LocalSearchScope，忽略注入 PSI。对父为赋值且左值与引用对象同一的项，普通等号右侧必须是字面量或仅以多项式递归包含字面量，不检查多项运算符种类。合格但在同块内且严格晚于 place 的项跳过。右侧不合格或遇 += 设置修改标志，最终丢弃全部候选。没有此标志才在末尾追加合格的变量初始化式。

DFA 的参数从声明范围开始，方法改取方法体，局部变量找所在代码块，其余取本类内最外块。若在匿名类中则逐级上提至匿名类外的代码块。取不到 PsiCodeBlock 时空列表。DefUseUtil.getDefs 的局部变量取初始化式，引用只处理位于赋值左侧的项，其他表达式直接加入。

unrollConcatenation 由后向前收集右值，缺失则失败。等号终止，其他只接受 +=，必须恰有一个前驱定义。局部变量前驱要有初始化式，引用前驱改取其父赋值继续，其他失败。仅一项直接返回。多项反序后用 ParenthesesUtils.getText(op,6) 取非转义文本，优先级数值大于等于 6 时加括号，用加号连接再建表达式。定义搜索还依赖控制流构造。

## 从列表拆出宿主

首个对象若为 String，作为当前前缀并再读一项。若已经是列表末尾则整个方法直接返回空。读到宿主且它是倒数第二项时，最后的 String 才作为当前后缀。中间字符串因此通常落到**下一宿主的前缀**。非宿主将不可解析标记置真。每一宿主先试文本块分段，无此结果时才在 282 调 BaseInjection.getInjectedArea。

### 值模式和忽略规则

* BaseInjection.setValuePattern 和 setIgnorePattern 使用 Pattern.DOTALL（32）。空模式清空。值模式先写字符串再编译，异常清除编译对象并记录，原字符串可能非空。这使 separateFiles 与 isTerminal 用的判断条件有区别。
* 无编译值模式取 ElementManipulators.getValueTextRange。否则让 LiteralTextEscaper 对值范围解码，在 StringPattern.newBombedCharSequence 上匹配。getMatchingRanges 从 0 起，起点严格小于长度才 find(start)。只添加存在的捕获组 1 至 groupCount，跳过起点 -1 的组。没有捕获组时在 31 直接到 97。存在捕获组时最后一次写入的组起点若不小于整个匹配终点，在 91–94 退出。否则 98 用整个匹配的末尾再查。各捕获范围两端分别 getOffsetInHost。
* 对所得范围逐项 assertProperRange，382 构造 dynamic=true 的语言包装。同一宿主合并时只给首段前缀和末段后缀，分文件时每段都拿前后缀。结果为空则退出。456 调 shouldBeIgnored，将每个 InjectionInfo 的**宿主完整值**解码加入缓冲，项间插入 LF。同一宿主分多段会多次加入。忽略模式用 find，成功则丢弃本批。
* 530 分文件时逐个单项列表注册，强制不可解析标记为 false。601 仅引用注入也逐个注册，但保留标记。631 其余一次注册全表，返回值收集非 null 的宿主与语言对。

### 文本块

getTextBlockInjectedArea 的 22 用 PsiLiteralUtil.getTextBlockIndent，51 模板片段用 PsiFragmentImpl.getTextBlockFragmentIndent。后者无模板父节点返回 -1。25 查**模板**的 FRAGMENT_INDENT_KEY，无缓存时按序拼全部片段的原文，108 拆文本块行，失败返回 -1，122 求缩进，127、136 把结果写在**当前片段**。

缩进不大于 0 时单段返回整个值范围。否则 87 求首行起点。普通字面量及 TEXT_BLOCK_TEMPLATE_BEGIN 最多跳过缩进数量的空白，遇 LF 或非空白即停，其他模板片段不剥首行。循环查 LF，索引大于 0 才进入。121 从 LF 向前跳过空白，前一个字符为反斜线时终点取该反斜线之后，否则含 LF。下一行起点取当前 LF 之后加缩进与下个 LF 位置的较小值，无下个 LF 时不截断。240 仅当最终起点严格大于值范围终点才略去尾段，等长也添加。

Rust 对照 `76d1a4b` 的 `crates/java/src/resolve/injected.rs` 中 Offsets.add 会忽略空段。上述前后缀合并、值模式筛选和变量取值均早于该层的位置换算。另见[常量求值](constant-evaluation.md)及[文本块与字面量](constant-literals.md)。
