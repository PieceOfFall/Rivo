# 从名称和内容定位文件

项目搜索只读取授权的工程目录。普通文件和文本搜索无需 Java 环境。Java 和 Kotlin 声明从 Rust 索引查询，项目 JDK 8 可以直接使用。

## 查找声明

下面的请求都使用 search_symbol。行和列从 1 开始，列按 UTF-16 代码单元计数。

| 目的 | 参数 |
| --- | --- |
| 按类名缩写找 HttpClient | `{"q":"HCli"}` |
| 只在指定的模块里查方法 | `{"q":"UserService.findUser","paths":["user-service/src/"]}` |
| 按方法名的单词开头搜索 | `{"q":"getDN","limit":20}` |
| 跨类名和方法名查找 | `{"q":"User*get"}` |
| 查询中文标识符或常量 | `{"q":"用服"}` 或 `{"q":"UTN"}` |
| 同时查 SDK 和依赖 | `{"q":"java.util.ArrayList","include_external":true}` |

* 名称支持连续片段、按单词首字母缩写、星号和空格分词。单个字符优先按名称前缀查找。在截断前先区分类型和成员，再按匹配程度、名称和位置排序。相同的查询、范围和源码版本下，减小 limit 保留原列表的前几项。缩写首字母的大小写、跳过的单词、限定类名是否完整都会影响次序。使用大写缩写可以提升匹配首字母的名称，例如 US 查 UserService。分词时会考虑下划线、数字、拉丁字母大小写以及汉字。
* 严格模式下，裸方法名会合并同一搜索范围内已确认的覆写。想看某个具体实现，使用 `ClassName.methodName` 或限定到该文件。增强模式保留每个声明，可继续调用 find_implementations 和 find_usages 区分实现及引用。结果指向声明的范围，修改前请核对签名和绑定。
* 第一次使用工程时，索引准备使用项目操作的时限。默认总时限 120 秒。就绪后搜索阶段最多 10 秒。取消请求会同时取消这两个阶段。也可用 `rivo --root /path/to/project index` 预热缓存。
* 模糊匹配适用于工程源码。外部类和成员仍以名称片段及限定名为主，首次外部成员查询需要读取库。混合大小写、多段星号、超长模式和部分非拉丁文字的分词可能不同于 IDEA。超过 127 个非分隔字符的模式只做连续片段匹配。

## 路径与内容

search_file 的 q 是文件 glob，例如 `**/src/**/*.java`。search_text 是大小写敏感的固定文本，search_regex 支持正则表达式。三者都可以用 paths 限定范围。传 `["src/","!src/test/"]` 递归搜索 src，排除测试目录。只传目录名 src 则仅选中它的直接子文件。

* 设置 limit 限制返回量。默认 1000，最多 5000。遇到 more 或 partialResultReason 时缩小路径范围或细化查询。结果没有下一页游标。
* 严格模式的文件搜索按每个目录中可见条目数、文件名的 Java 哈希和目录读取顺序计算同目录顺序，截断发生在排序后。待排序路径和条目开销合计最多 16 MiB。增强模式按路径遍历。
* 已经打开过的 IDE 工程可以复用全局文件名索引。旧文件名的优先级、跨目录次序、并行文本搜索和同名重载次序没有稳定保证。需要可复现的集合时，请缩小范围并检查截断标记。
* 严格模式会转换常见 Java 正则语法。无效正则返回空集合。增强模式可直接看到语法错误。大文件、超时和回溯限制仍适用。

## 构造器和方法的调用树

`analyze_calls` 接受 `symbolFqn`、`analysisKind` 和 `depth`。在 Java 的严格模式里，有显式构造器时，查找入口通常写两次类名。比如下面的调用需要工程中有名为 `demo.Order` 的类。

```sh
rivo --root "$PROJECT" call analyze_calls '{"symbolFqn":"demo.Order.Order(java.lang.String)","analysisKind":"OUTGOING_CALLS","depth":2}'
rivo --enhanced --root "$PROJECT" call analyze_calls '{"symbolFqn":"demo.Order(String)","analysisKind":"INCOMING_CALLS","depth":1}'
```

* 严格模式用 Java 限定名区分重载。简单类型名、参数列表里的额外空格和缩写可能使搜索返回多个候选。遇到歧义，先用 `search_symbol` 确认包、类和形参类型。JDK 8 上，`java.lang.Object.Object()` 可命中构造器和管理接口的 `getObjectName()`。这个例子可用 `java.lang.Object.Object` 定位构造器。
* JDK 8 里有源码附件时，`Object.getClass()` 可以回到 `src.zip`。隐式构造器和编译器生成的 `AccessMode.values()` 可以定位到 `rt.jar` 的类文件。读取这些声明不执行类的初始化代码。
* Java 允许无返回值的普通方法与类同名，如 `void Order() {}`。严格模式可能把它与构造器显示在同一条调用路径，合并次数后按第一处调用展开。增强模式保留 `demo.Order()` 和 `demo.Order.Order()` 两个路径。写操作始终独立核对声明和引用。
* 继续展开时，复制上一次结果中的完整 `treePath` 数组，保留原来的 `symbolFqn` 和方向。路径中的参数按显示格式书写，构造器在路径里只显示一次类名。不要把路径手工改成入口的限定名格式。
* 匿名类可能有相同的可见方法签名。严格模式按 IDEA 展示的路径合并这些节点，累计次数。继续展开时只选其中一个实现。增强模式用不同的源码身份区分它们。涉及多处修改时，先核对每个声明的文件和行号。
* 短名称搜索也会匹配 SDK 和依赖里的符号。严格模式的候选上限是 500。类型会占用名额，字段也会参与排序，最后只显示可调用项。只看到几个方法时，仍可能有其他方法排在上限以外。可用包名、类名和完整签名缩小范围。
* 在[缩写样例](../../tools/compat/calls/unqualified.py)中，裸名称 `planqe` 可以找到 `planQueryEngine` 和 `planQuickEntry`。限定类名后使用 `words.Dispatch.planQE` 指明单词首字母。要选择其中一个方法，传入 `words.Dispatch.planQueryEngine()`。候选次序可能与 IDEA 有差异。
* 严格模式下，超过七个参数的调用节点会省略后面的类型。复制 `treePath` 时保留省略号。直接查找重载时，使用完整的声明签名。沿着 JDK 8 的入向调用树，可能遇到只存在于 `src.zip` 的工具或其他平台源码。这类文件可以用于导航，工程编译时仍需要实际依赖。
* Java 8 的方法引用还包括可以绑定的 `getMethod` 与 `getDeclaredMethod` 字面量。严格模式的调用树允许按唯一可见名称查找。增强模式的查找与改名还会核实擦除后的参数类型。Spring 测试的 `invokeGetterMethod` 和 `invokeSetterMethod` 可依据目标类型和属性名参与未使用检查。
