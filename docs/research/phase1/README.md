# 第一阶段 · IDEA 四个入口的完整依赖

[执行方案](../../IDEA_ALIGNMENT.md)把跟踪依赖放在移植、消费者验证和优化之前。本轮先把四个工具作为一组。四个入口共享工程、解析、字节码和缓存。仅凭某一条检查、某一个样例或某一处性能数据，无法判断整个组已逆向完成。

## 当前结论

**尚未通过。** 现有的[工具清单](../idea-tool-map.md)列出 89 个非界面工具的 Rust 路由。[共享语义复核](../idea-shared-semantics.md)记录了一批已确认的分支。当前四个入口都有未解释的依赖。此前已有局部移植、回放和性能实验，不能用这些结果代替第一阶段验收。保留已有记录，不据此推进下一阶段。

当前只进行同版代码逆向。已有运行结果和输入索引保留为历史记录。下表按入口列出可阅读的主链和仍需展开的依赖，尚无一项通过完整验收。

| 入口 | 已追到的调用链 | 仍需沿代码核对 |
|---|---|---|
| get_file_problems | [请求和输出](lint-entry.md) → [主检查](main-passes.md) → [普通高亮](general-highlighting.md) → [Java 分派](java-dispatch.md)、[未使用导入](unused-imports.md)、[注入高亮](injected-highlighting.md)、[局部检查](local-execution.md)、[检查方案](profile-selection.md)与[诊断转换](local-highlight.md) | 外部检查执行、检查器注册与作用域、抑制、注入器的触发条件、Java 各检查器的内部判断、控制流和数据流 |
| lint_files | [批量选择、逐文件失败与合并](lint-entry.md) → 与单文件共用的[主检查](main-passes.md)、[注册来源](inspection-registry.md)及[局部问题输出](local-highlight.md) | 主检查的内部依赖、跨文件取消及缓存、并发结果顺序、无 ID 和非首录检查的来源 |
| get_symbol_info | [定位与文档目标](symbol-entry.md) → [引用](reference-resolution.md) → [重载选择](overload-order.md)与[泛型会话](inference-container.md) → [替换](type-substitution.md)与[访问判断](member-access.md) → [编译声明与源码](classfile-navigation.md) → [文档分派](javadoc-generation.md)、[签名](javadoc-signatures.md)、[常量](constant-evaluation.md)、[标签](javadoc-sections.md)、[外部文档](javadoc-external.md)、[行内标签与片段](javadoc-inline.md)、[Markdown 转换](symbol-markdown.md)及[注入偏移](injection-offsets.md) | 编辑器、注入器选择、扩展拦截、目标指针、Markdown 解析与代码高亮、外部读取和失效后的恢复 |
| analyze_calls | [根、树和渲染](calls-entry.md) → [Java 入向与出向](calls-java.md) → [类成员](class-members.md)与[补充声明](generated-members.md) → [方法候选](method-candidates.md)及[方法引用](method-reference-search.md) → [继承签名](method-hierarchy.md)与[父方法](super-search.md) | 索引候选、引用和覆写搜索扩展、可达作用域、合成身份和跨语言归属 |

共享层从[模块与根](module-order.md)、[上下文](context-selection.md)、[文件视图](file-views.md)分到[Java 源码](java-psi-creation.md)与[二进制](classfile-psi.md)。从[存根写入](stub-index-keys.md)、[声明查找](declaration-lookup.md)和[模块访问](java-module-access.md)可继续追到[方法查找](java-method-lookup.md)、[附加约束](inference-order.md)及[变量回填](inference-bounds.md)。还要逐层检查源码语法和恢复、索引的读写与有效性、SDK 选择、类型转换、空性和契约的来源、控制流与数据流。下面的条目用于复查具体方法，条目数量不能作为完成率。

## 可追溯的证据

### 入口、请求与输出

* [输入与首录摘要](inputs.md)保留六项目的请求顺序、参数范围、错误响应及超时项。
* [调用层级入口](calls-entry.md)核对选根、建树、缓存、聚合、排序、分页和普通超时文本的调用位置。
* [Java 调用层级](calls-java.md)继续追入向搜索和出向树，包括构造器、归属、递归、引用合并与覆写缓存。
* [符号与文档入口](symbol-entry.md)从 JVM 方法偏移区分引用、文档目标、候选和异步输出，记录两处不同的 Kotlin 默认值。
* [检查入口与输出](lint-entry.md)按两个入口追踪参数校验、索引同步、主检查预算、写操作、文件级失败与响应聚合。

### 检查、高亮和导入

* [诊断与检查注册](inspection-registry.md)将 109 个首录标识映射到 14 份声明和 15 个实现归档。另有 22 条无标识的诊断。
* [主检查的构造和合并](main-passes.md)追到六个工厂、并发收集、外部工具条件及各层列表的顺序。
* [普通高亮的分派](general-highlighting.md)说明 PSI 节点遍历、缓存、访问器替换、父节点跳过、注解器及两种过滤上下文。
* [Java 的 474 个错误定义](java-error-kinds.md)逐项列出字段初始化位置、539 处静态读取、消息键和位置、提示、类型等覆盖项。
* [Java 的 82 个访问方法](java-dispatch.md)追到访问器状态、240 个错误标志读取位置、语法错误选择和高亮构造。
* [Java 文件作用域和候选来源](import-scope.md)说明显式、星号、模块和隐式导入的查找顺序、缓存、遮蔽与候选携带的上下文。
* [未用导入和输出标识](unused-imports.md)从引用登记追到语句筛选、模块可达性和最终缺失的检查 ID，区分全局检查入口。

### 引用与声明作用域

* [引用、类型与常量缓存](resolve-cache.md)比较八个解析分区、递归退出、临时类型绑定、依赖和失效，区分空数组与空引用。
* [两类引用和限定符](reference-resolution.md)比较缓存未命中后的变量、方法、类、包分派，核对六种引用、失败重试和替换顺序。
* [局部声明与变量冲突](lexical-scope.md)逐层还原声明可见区、静态上下文、继承路径和候选集合的就地修改。
* [类成员缓存与继承遍历](class-members.md)核对按名查找、全量遍历的顺序、作用域修正、原始类型替换和扩展成员入口。
* [补充成员与导航身份](generated-members.md)从源类内部缓存追到枚举、record、JShell 和 Lombok 声明提供器，区分声明和调用位置扩展。

### 工程、上下文和 PSI

* [解析范围与使用范围](file-scopes.md)核对文件、复制件和注入窗口的搜索起点，区分 Java 配置、依赖方向、JPMS 排序和多版本 JAR。
* [模块依赖与库的遍历顺序](module-order.md)追到 5 种工作区依赖、编译与测试位、导出边、构建系统处理器和根缓存。
* [根排名与共享源码](root-ranking.md)从构建配置、代码上下文和文件集追到根的实体标识、比较顺序、重复归属和未知值。
* [共享文件上下文与失效](context-selection.md)区分任意、默认、候选与首选上下文，核对文件移动、工作区变更及局部重查的失效范围。
* [文件视图、上下文绑定与复用](file-views.md)从 PsiManager 查文件追到三种缓存、任意上下文的首次绑定、失效重建和智能指针映射。
* [Java 源文件、语言级别和建树入口](java-psi-creation.md)核对文件类型与语言替换、两种大小限制、源码和库的语言级别，以及普通解析和索引解析的区别。

### 编译声明与源码对应

* [类文件的 PSI、索引与镜像](classfile-psi.md)核对反编译器的选择、内部类识别、损坏类的处理、文档偏移和重新加载。
* [从编译声明回到源码](classfile-navigation.md)核对运行库、SDK、脚本和多版本 JAR 的源码选择，追到类、字段、方法与参数的对应条件。
* [Java 二进制的成员和模块](binary-stubs.md)从两次 ASM 遍历追到成员筛选、构造器、省略参数、record、类型注解入口和模块声明顺序。
* [class 参数的下标、名字与覆盖](binary-parameters.md)追踪修改版 ASM 对调试信息的读取顺序，区分参数注解、局部槽、源码名与镜像名。
* [二进制泛型签名与类型注解](binary-signatures.md)核对缺失上界的占位、内部类的类型路径、声明注解与类型注解的不同下标、持久化和读取。

### 存根、索引与查名

* [声明索引的构造、读回和失效](stub-lifecycle.md)比较索引准入和现场重建，追踪轻量树、根次序、版本、文件戳和重索引。
* [Java 声明的 40 个节点与 13 个索引键](stub-index-keys.md)逐项核实序列化、轻量工厂与 PSI 构造的绑定位置，区分类、注解、成员、基类和形参类型的入索引条件。
* [源码的声明、类型与初始化值](source-stubs.md)沿轻量工厂追到字段、构造器、参数、类型注解、枚举、函数表达式及声明缺失时的 PSI 回退。
* [短名、全名与声明等价](declaration-lookup.md)区分相同类名的遮蔽、方法和字段的去重、有限收集与三个语言扩展的合并顺序。

### Java 模块系统

* [Java 模块名查找](java-module-lookup.md)区分显式模块、两类自动模块、JPS 回退、描述符版本和 SDK 候选。
* [描述符归属与可读图](java-module-graph.md)核对生产和测试来源、库根、依赖方向、传递性、导出、服务发现与环。
* [JPMS 引用和访问判断](java-module-access.md)按代码区分未命名模块、读权限、定向导出、SDK 根和编译选项。

### 方法查找和重载

* [调用入口和构造器](java-method-lookup.md)核对限定表达式、枚举覆写、交集、this、super、new 以及默认构造器的两种加入方式。
* [方法候选与层级停止](method-candidates.md)区分声明接收、可见性、静态问题、变长副本、结果缓存和重复消解。
* [Java 重载消解顺序](overload-order.md)对照两遍参数计数、继承签名、访问等级、三态过滤、适用等级和最终等价。
* [潜在兼容性、适用等级与替换缓存](method-applicability.md)核对实参数目、函数式目标、raw、变长尾部、返回约束和推断错误。
* [更具体方法与目标类型](method-specificity.md)核对逐位置装箱、双向推断、变长与继承决胜、lambda 和精确方法引用。

### 会话、目标类型及函数式表达式

* [泛型推断入口与嵌套会话](inference-container.md)核对顶层调用选择、可缓存条件、变量克隆、子调用失败恢复和最终回填。
* [推断变量与约束输入](inference-inputs.md)区分变量创建、初始上界、适用性相关实参、额外约束及忽略传播。
* [返回目标与通配符捕获](inference-targets.md)核对上下文、提早实例化、捕获上下界、可空性及类型兼容约束。
* [表达式兼容约束](expression-inference.md)区分缺类型、nullType、未解析类、嵌套 poly 调用以及失败和擦除传播。
* [函数式接口与 ground target](lambda-interface.md)追到单抽象方法的筛选、交集、通配符和显式形参约束。
* [Lambda 目标和返回兼容](lambda-compatibility.md)区分候选共识、潜在兼容、实际接受与推断约束，记录控制流取消路径。
* [受检异常约束](inference-exceptions.md)区分接口 throws 的已知和待推断部分、异常来源、合并与资源关闭。
* [异常处理位置与精确重抛](exception-handling.md)核对 catch、finally、初始化器、SAM、Lombok 和三种异常收集入口。
* [方法引用的成员和两次搜索](method-reference-search.md)追到精确性缓存、限定符、无构造器、数组和零或一偏移的冲突判断。
* [方法引用的泛型推断](method-reference-inference.md)区分搜索期间的候选推断、作为实参的化简，以及最终返回兼容检查。

### 约束求解和边界

* [约束化简与错误](inference-reduction.md)对照会话去重、失败位置、严格子类型、通配包含与相等约束。
* [变量边界的传播](inference-incorporation.md)核对并入顺序、通配捕获的三种方向、交叉变量与终止条件。
* [附加约束与变量顺序](inference-order.md)说明输入、输出、忽略集、临时类型、依赖环和外层继续求界的条件。
* [求界、一致性和回填](inference-bounds.md)记录普通实例化、合成形参、交集冲突、错误优先级和替换的回写位置。
* [最小上界与最大下界](generic-lub.md)对照共同父类遍历、实参合并、递归保护、数组和多重 catch 的缓存。
* [通配符、捕获和类型空性](wildcard-capture.md)追到两遍替换、递归保护、等价性、上下文及空性来源的运算。
* [类型替换器](type-substitution.md)区分缺键、raw、原始形参及捕获，核对形参顺序、空性传递和替换失败。
* [父类投影与作用域纠正](supertype-projection.md)区分三条层级缓存、跨模块查名、成员捕获、替换组合和层级缺失。

### 签名与继承

* [方法签名和擦除](method-signatures.md)区分普通签名、层级签名、改名统一、相等、子签名、返回替代和重排的交集界。
* [方法层级的构造](method-hierarchy.md)核对三种相等策略、父分支展开、返回竞争、强制合并、可访问边和缓存。
* [父方法查询和扩展执行](super-search.md)跟到 JLS 参数、Groovy 的条件、最深父方法去重、读锁、取消、异常与排序。

### 成员访问和调用结果

* [成员访问控制](member-access.md)跟到目录、片段、私有和受保护访问、跨包继承、模块及匿名类上下文。
* [调用表达式的类型](call-expression-type.md)定位多候选合并次序、getClass、raw 参数、重载期间的缓存绕行与空结果。
* [返回类型的空性扩展](call-type-nullability.md)追到 Stream、AssertJ、实参与变长形式、lambda 谓词和纯方法契约。

### 方法契约和副作用

* [契约选择和语法](method-contracts.md)核对库缓存、显式与推断来源、内置契约优先级、参数计数和互斥化边界。
* [内置方法契约](builtin-contracts.md)按指令偏移复核 40 处注册、分组顺序、第一次匹配与外层补充判断。
* [纯度、副作用与泄漏](mutation-signatures.md)分开注解解析、内置方法、调用现场、默认构造器和参数逃逸判断。

### 注解和空性

* [声明、类型与继承注解](annotation-lookup.md)从契约调用方追到目标适用性、缓存所属声明、父声明顺序和各个查询入口的差别。
* [推断注解的分派](inferred-annotations.md)列出默认服务的两种选取顺序、Protobuf 条件、Lombok 写入点和方法可覆写性。

### 源码方法推断及缓存

* [源码方法的推断顺序](source-inference.md)追到模式、匿名类和局部类、递归保护、契约合并与装箱次序和返回值检查。
* [源码推断索引](source-inference-index.md)核对方法序号、轻树和 PSI 的绑定、序列化、分离方法体与不一致时的处理。
* [单文件分析缓存](file-gists.md)区分未保存文档、持久化内容、项目键、失效戳、空值和批量文件事件。
* [参数非空推断](parameter-inference.md)按轻树节点还原队列、忽略和解引用，核实 try、短路、数组和同步块的处理次序。
* [源码副作用推断](purity-inference.md)核对实例写入、volatile 的局部查找、数组来源、递归和唯一调用的判定。
* [源码方法返回推断](return-inference.md)追查 switch 和 yield、反向查找变量值、空性合并、委托调用和递归。

### 预契约、访问器与表达式

* [预契约解释器](contract-interpreter.md)按轻树语句、表达式和短路条件还原预契约，区分单句、普通路径和默认返回。
* [预契约还原和委托](precontract-expansion.md)区分单句委托和普通方法调用，核对可变参数、布尔常量、调用者映射和条件过滤。
* [访问器与字段](property-fields.md)连接 JavaDoc 和副作用检查，核对源码索引、二进制方程、record 和显式 PSI 后备。
* [初始化表达式的副作用](initializer-effects.md)核对三态判定、方法调用、异常契约、模式变量和初始化列表的共享方式。
* [表达式与读写空性](expression-nullability.md)跟到 PSI 分派、表达式等价、实际不变性、父参数、枚举、Map 与迭代项。

### 符号文档与输出格式

* [符号文档的 Markdown 转换](symbol-markdown.md)从每个目标的 HTML 跟到 Swing 回调、空白、列表、引用、表格及样式栈。
* [Swing 的文档、空白和实体](swing-html.md)从同版 JBR 模块镜像追到解析回调、数字和命名实体、属性与异常。
* [HTML 标签恢复](swing-recovery.md)以 JBR 的内容模型与标签栈核查缺标签、表格、列表、未知元素和注释。
* [JavaDoc 工厂与正文分派](javadoc-generation.md)核对客户端设置、项目 JDK、容器信息、十二种目标、源码判断和内部后处理。
* [文档链接和锚点](javadoc-links.md)区分成员引用、HTML 三套签名、片段回退、索引不可用和 HTML 清理。
* [行内引用和片段所有者](javadoc-reference.md)跟到限定名、参数化签名、父方法过滤、片段缓存、短名和参数标签。
* [外部 JavaDoc 根和路径](javadoc-roots.md)沿模块、SDK、库到文档 JAR 的双向路径映射、扩展顺序和失效。
* [外部正文提取](javadoc-external.md)核对异步候选循环、读取方式、强制锚点、编码重读、段落顺序与链接改写。
* [方法注释和继承](javadoc-inheritance.md)从模板与导航元素追到委托、匿名类、父类和接口、Object、字段回退与继承行。
* [JavaDoc 表格和标签取值](javadoc-sections.md)区分按前缀或全名取标签，核对参数、返回值、异常、另见和未知标签的来源与顺序。
* [其他声明的正文](javadoc-declarations.md)类、类型形参、字段和颜色预览、局部与模式变量、参数、record、包与模块各自的入口和回退。
* [快速文档签名与类型](javadoc-signatures.md)核查修饰符、方法缩进、形参原始类型、类型界、数组、通配、泛型替换和 unresolved 回退。
* [文档注解的筛选与打印](javadoc-annotations.md)声明和数组维度的来源、可见性、重复、解析失败、字段值链接与推断提示。

### 文档签名读取的文件设置

* [按文件选择代码样式](file-code-style.md)定位签名缩进的项目来源、缓存命中、异步更新、提供器和文件覆盖。
* [缩进的采样、统计和回写](indent-detection.md)从行首块遍历到父级缩进栈、严格阈值和异步失效，核对语法树近似的差异。
* [EditorConfig 搜索和合并](editorconfig-resolution.md)追踪项目边界、错误、ec4j 分段、glob、默认缩进和缓存失效。
* [EditorConfig 选项和提供器](editorconfig-options.md)核对有效配置怎样拦截自动检测、通用和语言选项的两次遍历、依赖写入及旧模式。

### 初始化器和共享常量求值

* [初始化器、值标签和常量显示](javadoc-initializers.md)分开原文、计算值、枚举实参、值标签渲染和检查器的要求。
* [Java 字面量的求值](constant-literals.md)验证数字边界、文本块的缩进与尾空白、Unicode 和八进制转义，并记录反编译器的局部变量误读。
* [从常量表达式到值](constant-evaluation.md)语言分派、结构判断、编译节点、访问顺序、表达式缓存、字段缓存与递归。
* [求值器的表达式与运算](constant-operators.md)还原取值顺序、数值转换、类对象拼接、比较、位移与两种溢出模式。
* [字段初始化器的可信性](initializer-trust.md)核查三个扩展、Lombok 注解和索引状态、构造器、异常、分支和方法递归。

### 文档正文和片段

* [注释正文和行内标签](javadoc-inline.md)核对 12 个具名标签、未知标签、节点间空白、继承时的 Markdown 转换与 HTML 代码块截取。
* [JavaDoc 片段的输入和输出](javadoc-snippet.md)区分注入与显示语言、每行偏移、外部文件和 Java 叶节点的链接。
* [片段标记的解析、范围和替换](snippet-markup.md)跟到指令先后、作用区域、属性错误、选择器、替换和链接生成。

### 注入文件和位置映射

* [注入的发现和缓存](injection-lookup.md)检查宿主身份、扩展顺序、父链上的空结果、未提交文档和光标边界。
* [注入文件的创建与复用](injected-file-creation.md)反查注册、解码、虚拟窗口、树叶回写、范围重叠和文件合并的条件。
* [宿主、窗口与解码坐标](injection-offsets.md)核对多段空隙、光标选边、区间裁剪、行号、冻结窗口和可编辑区域。
* [注入器能处理的宿主类型](injector-host-types.md)核对 74 条 XML 声明、73 个实现的类型来源，含继承、延迟初始化、UAST 与旧接口。
* [注入诊断回到宿主](injected-highlighting.md)区分宿主搜集与视图去重、访客和注解器两种范围来源、行末处理、修复映射、背景和语法的数值门槛。
* [宿主提交与注入重解析](injection-reparse.md)从提交线程跟踪旧窗口选取、两次宿主定位、差量生成、指针替换和缓存发布时间。
* [智能指针的事件重放](marker-updates.md)核对全量替换、严格行映射、贪心端点、零长范围、移动插入及差量失败后的坐标计算。

### Java 字符串、注释与配置

* [Java 与通用注入规则](injection-performers.md)从语言和元语言的合并顺序追首个配置、临时位置、注释、主执行器和回退，区分声明已处理和注册成功。
* [Java 拼接和注入注册](concatenation-registration.md)跟踪表达式锚点、正负缓存、JPA 与 Groovy 条件、语言 ID 查找及文件与引用结果的分流。
* [Java 注入的声明与方法](injection-java-context.md)从短名索引追到变量引用队列、参数绑定、继承注解和 XML 的停止顺序，区分候选与真正命中。
* [注入文本、占位和范围](injection-operands.md)从操作数展开、表达式替换和四种数据流选项追到值模式、文本块的缩进、忽略条件和分段注册。
* [格式字符串注入](injection-format.md)核对 format 和 formatted 的签名与位置、参数递增和复用、空片段、替代文本及异常分支。
* [注释声明语言的生效范围](injection-comments.md)核对注释筛选、键值解析、最近注释、共同父级和中间宿主的阻断条件。
* [IntelliLang 的配置合并](injection-configuration.md)核实应用、项目与扩展提供的规则如何解析、去重、合并、序列化，以及卸载期间的延后导入。
* [内置注入资源清单](injection-config-resources.md)按发行包资源摘要列出 26 份配置里的 176 条 Java 声明、478 个位置和两个明确禁用的位置。
* [注入位置模式的执行](injection-patterns.md)从文本解析与延迟反射跟踪参数、名字、擦除类型和父类匹配，按发行配置核对每种条件的出现次数。

### 局部检查的调度和结果

* [局部检查的工具筛选](local-tools.md)核对工程类型、配置级别、全局工具转局部、两次文件抑制、索引状态、语言与方言过滤。
* [检查会话与增量回调](local-execution.md)追踪访问器构造、主检查的索引状态、声明生命周期、每次新增的描述符和按完成时间追加的高亮结果。
* [访问器类型与历史排序](local-visitors.md)核实反射停止边界、类型提示、按节点旧高亮排序，以及按各严重度首次报告时间调度工具。
* [局部检查的并发与注入](local-injected.md)区分顺序与并行的启动时点、读权限失败、同窗去重、抑制和重建宿主高亮的条件。
* [检查描述符的创建和定位](local-descriptor.md)核对元素、引用和区间各重载，拆开公共锚点、真实范围、行号与导航位置。
* [诊断描述和提示模板](local-message.md)区分两次 HTML 判定、引用文本范围、截断与空白处理、提示和最终消息。
* [局部高亮怎样进入 MCP](local-highlight.md)核对三种工具标识的用途、12 种高亮类型、快速修复、样式选择、过滤和写回。
* [检查级别的来源和顺序](severity-registry.md)追到标准级别、五个扩展、自定义序列化、热卸载恢复和 MCP 数值阈值。
* [外部检查配置](profile-script.md)核对配置插件的覆盖入口、可信项目条件、YAML 文件优先级、名单应用和缓存失效。
* [MCP 和当前检查方案](profile-selection.md)说明一次批量读取与逐文件管理器的关系，追到项目、应用和旧版配置的回退。
* [检查方案列表和重名处理](profile-load.md)核对目录与 IPR 输入、XML 名称、冲突、延迟读取和整批替换。
* [检查配置变更后的生效顺序](profile-reload.md)核对 VFS 事件、延迟合并、删除与更新排序、active 指针以及应用批次。
* [48 个检查配置合并器](profile-merge-ids.md)按同版类核对新短名、旧键、额外抑制 ID，展开 20 个命名规则及 Groovy 包装。
* [合并检查的分支与默认设置](profile-merge.md)区分读取、比较和标记，核对自定义来源、命名包装、Javadoc、常量、重复代码和未使用声明。
* [检查器工厂、ID 和实例](profile-supplier.md)核对应用服务注册、合法性、显示键和缓存，区分创建副本与读取配置。
* [项目动态检查](profile-dynamic.md)追到扩展变动、脚本编译状态、包装器共用和方案更新。
* [全局检查的局部实现](global-local.md)列出 56 个全局声明中 12 个局部入口的实例来源和身份。
* [2,308 条声明的静态分派](inspection-dispatch.md)按同版 XML、类继承和 JVM 方法描述符逐项核对入口，附带摘要。
* [检查方案初始化](profile-initialization.md)核对懒加载、旧格式、父方案、锁定、动态子项及写回的先后关系。
* [方案里的作用域](profile-scopes.md)区分总开关、默认状态、列表顺序、注入文件、级别与实例的查找。
* [作用域存储与查名](scope-names.md)追到本地、共享、预定义和匿名作用域，分清初读与失效后查找。
* [作用域表达式解析](scope-parser.md)核对词法、扩展选择、括号和布尔组合、模块模式、错误与引用。
* [路径和模块匹配](scope-paths.md)追完整正则转换、项目与外部文件、模块组、库、基目录和数据源。
* [Java 包作用域和根](scope-packages.md)按源码、测试、库、已有问题和普通内容分别追到文件索引、包前缀与多版本根。
* [已有问题的来源](scope-problems.md)核对 problem 包作用域读取的两张表、Java 编译排除、11 个筛选器和后台复查。
* [InspectionGadgets 访问器](gadgets-visitors.md)核实 642 条声明到第一个访问器、文件条件和报告方法的分派。
* [InspectionGadgets 报告锚点](gadgets-reporting.md)核对公共访问器选取位置、生成修复与消息、传递范围和信息级判断。
* [资源创建的八个专用检查](resource-creation.md)核实每项可接受的方法、限定符、类型、工厂关闭和共同报告条件。
* [资源绑定、关闭和逃逸](resource-escape.md)核对相邻语句、finally、调用参数、循环与契约返回位置。
* [契约如何指回调用表达式](contract-return-place.md)补全失败条件、互斥、隐式限定符和可变参数的返回位置。
* [AutoCloseableResource 独有判断](auto-closeable.md)追构造、调用、构造器引用、Files 流、契约、Lombok 和方法排除。
* [Java 特性和语言级别](java-features.md)按同版 88 个特性、37 个语言级别追可用性、预览与退出条件。
* [局部检查可用性](local-gates.md)2,252 条局部声明的文件入口、特性要求和会话钩子。
* [输出调用的日志断点建议](logpoint-inspection.md)解析两种 println，区分模块关闭、注册和最终输出，追到行间断点的类型、行和占位。
* [日志断点目标行](logpoint-anchors.md)查找语句、分支可达性、块尾兜底和调试器实际遍历 PSI 的两套判断。
* [Spring 库与版本判断](spring-library.md)项目库表、坐标与文件名、模块版本、预发布标记比较和根变动失效。
* [Spring 组件语义](spring-stereotypes.md)跟踪 SemService 和 JAM 的子键、直接注解模式、组合注解、扩展与缓存。
* [字段注入建议](spring-fields.md)从 UAST 入口追到模块注解集、元注解作用域、后处理器、整类排除与源注解定位。
* [Spring Bean 的两次检索](spring-bean-search.md)区分存在性与具体映射、两种模型遍历、声明和有效类型、同名筛选与缓存。
* [Spring 模型的选择](spring-model-selection.md)从类找到上下文，区分模块与依赖、显式配置、局部模型缓存和自动发现的强连通分量。
* [Bean 的有效类型](spring-effective-types.md)五个提供方的输入、顺序、失败、额外类型与泛型回退。
* [FactoryBean 的产物](spring-factory-products.md)对照 100 条资源记录和实际选择，追踪继承、源码、ASM 指令与两层泛型回退。
* [工厂属性与专用解析器](spring-factory-resolvers.md)固定名称、Java setter、XML 引用、代理、方法、字段、Mapper 及字符串回溯。
* [抑制器选择与 ID](suppression-dispatch.md)涵盖 2308 个声明的名称来源、专用覆写、模板语言、别名回退和登记顺序。
* [Java 语句和声明抑制](java-suppression.md)追到注释分组、变量常量、Generated、包、反查及高亮位置。
* [Lombok 文档抑制](lombok-suppression.md)核对首个标签、库与导入可用性、字段和类处理器的两组查重规则。
* [Lombok 命名与配置](lombok-naming.md)区分可生成名称和查重名称，追到配置词法、索引、目录操作和失效。
* [五条 UAST 抑制规则](suppression-frameworks.md)追到 Spring 缓存语义键、Optional 的文件与类判断、CDI 注解来源和 Micronaut 注册。
* [冗余抑制的局部重查](redundant-suppressions.md)含 30 条语言注册、第二轮的执行条件、Java 与 Kotlin 的反查与范围。
* [外部检查队列](external-queue.md)沿同一文件的替换、延迟、拒绝、取消、重排与完成回调核对。
* [外部检查的收集与发布](external-execution.md)含 19 条注册、14 个实现、无编辑器重载、异常与等待。
* [外部注解转诊断](external-highlights.md)区分修复键、工具归属、显示列表、原列表和 MCP 的位置字段。
* [Javadoc HTML 外部诊断](javadoc-lint.md)从 JDK 选择和命令输入到输出解析、位置恢复、修复键与缺失 ID。

## 复核顺序

1. 从同一构建的 MCP 注册和适配代码确定参数、读取范围、线程切换及每种返回。固定首录后再做单变量对照。
2. 为每一个决策注明 IDEA 的类、方法、分支条件、产出的事实、消费者与 Rust 中的对应位置。接口继续追到实际实现，扩展点继续追到注册、启用和调用位置。检查调用者使用数据的方式。
3. 把同一个事实在多个入口中的用法放到一起。分别记录源码、依赖、SDK、注入文件和未解析状态。说明对象身份、缓存键、作用域、生命周期和失效条件。
4. 用最小正反例或运行时观察区分相邻分支，保留反序、缺失、歧义、错误和超时。对暂时无法观测的条件写明限制和下一处取证位置。不能把静态可达、实际进入和返回一致合为一个数字。
5. 每一处差异都回到最早分歧的输入或分支。遇到新的传递依赖，补到本阶段。四项逐一检查后再决定能否进入移植。不得用完成的规则数抵消尚未查清的依赖。

## 状态如何判定

* **已定位**表示找到同版方法、配置或扩展声明。单独发现类名、反编译文件、一次调用或结果相同都不足以证明逻辑。
* **静态核实**表示已经查看调用与被调用方、输入、分支、失败路径、顺序和相关缓存。需要说明动态分派和数据从何产生。
* **对照核实**表示在静态核实之上，还有能区分各分支的输入及中间事实或响应。需要保留反例和已知限制。
* **待查**表示还有影响判断的条件或数据来源不明。能继续沿着声明、实现、字节码、运行时继续查的，记录下一步。存在待查项的链不能标记完成。

检查的启用和适用范围取决于工程与配置。首录中出现的标识只是已触发的部分。未出现的检查、无标识的诊断、动态提供器与命中前就退出的分支需要单独归档。对照结论始终注明版本、语言和验证范围。
