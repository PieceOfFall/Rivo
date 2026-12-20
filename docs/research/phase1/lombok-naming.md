# Lombok 访问器的名称和配置来源

IU-263.8311.190。[字段文档抑制](lombok-suppression.md)与[生成声明](generated-members.md)都依赖字段名。以下只看插件中的实现，不从 Lombok 编译器的惯例推断。

## 构造 AccessorsInfo

buildFor(field) 分别收集字段、所属类的 lombok.experimental.Accessors。类从自身到每一层 containingClass。每层 combine 用外侧补内侧的 null 布尔值及空 prefixes，最后再以类结果补字段。读取 chain、fluent、makeFinal 时取显式声明，prefix 取字符串列表，空列表仍可继承外层。接受预先收集的 classAccessorsValues 的重载也先取字段值。

有类时 buildAccessorsInfo 用 ConfigDiscovery 补缺失布尔与空前缀。另从配置读 getter.noIsPrefix 和 accessors.capitalization。没有类则缺省 false、显式前缀、BASIC。最终 chain 为显式或配置的 chain 为真，或者 fluent 为真且注解没有声明 chain。注解显式 false 会阻止后一个条件。ConfigKey 对上述项的默认值为 false、前缀空、大小写 BASIC。

* removePrefix 没有候选返回原名。35 顺序遇空串也直接返回原名。非空前缀要求字段名更长且 62 startsWith，88 前缀末字符为字母时 96 后一字符不得小写。取第一个通过者，将其后首个 char 在 107 转小写，拼回余下部分。没有合格项给 null，acceptsFieldName 仅判断此结果。
* CapitalizationStrategy.convertValue 忽略大小写匹配，未知给 BASIC。BASIC 对非空后缀只把首个 Java char 转大写，已经大写保留。BEANSPEC 进入 StringUtil.capitalizeWithJavaBeanConvention，第二个 char 大写时原样返回，否则 capitalize。buildName 将指定前缀和此结果相连。
* LombokUtils.toAccessorName 对不接受的字段给空串，fluent 直接给去前缀的名。基本类型 boolean 且未禁用 is 前缀时，若名以 is 开始、长度大于二且第三个字符非小写，先去掉 is。getter 用 is，setter 用 set。其他情况用 get 或 set。
* toAllAccessorNames 用来查重。11 去前缀失败给空集合，27 建 HashSet。基本类型 boolean 在 47 保留完整基名并在上述 is 条件成立时追加去 is 的基名，fluent 时把追加名首字符改小写。fluent 在 63 全部加入，其余在 111 加常规前缀，在 123 两种前缀不同时 136 还加布尔前缀。这里没有读取 getter.noIsPrefix。非布尔 fluent 在 165 把首字符转小写后加入，其余在 194 加常规前缀。

## 配置文件中的键和值

intellij.lombok.xml 注册 ConfigDiscovery 应用服务、LombokConfigIndex 及异步文件监听器。静态展开 LombokConfigLexer 的六份压缩常量，并逐个对回 class 常量池。两级字符表长 4352 与 27648，18 个状态，12 个字符类，转移表 156 项。advance 按码点走转移，保留最后接受位置，属性位 8 可提前终止。

* 初始、值、分隔符三种词法模式分别从状态 0、1、2 开始。空格、制表符、换页符可连续作为空白，CR 或 LF 成功匹配时回初始。井号开始的注释读到换行前。解析器的注释集含 COMMENT。
* 初始态接受键字符。ASCII 包括大小写字母、数字、点，不含下划线。全表含 126274 个可用于键的码点，包含专为识别小写 clear 划分的五个字符。完整 clear 到状态 17 回初始，若再接键字符则回普通 KEY。KEY 进入分隔符模式，正负号发 SIGN 保持此模式，等号发 SEPARATOR 转到值模式。
* 值首部空白独立跳过，若首个非空白为井号则成注释。已进入值状态 9 后，井号也是值的一部分。水平空白暂入非接受状态 14，后接非换行且非水平空白才回到 9，所以内空白保留、尾空白排除。VALUE 返回初始态。未接受的非法单字符可产生 BAD_CHARACTER。
* LombokConfigParser.simpleFile 循环尝试 item_，使用递归与零进展保护。按 property、cleaner、COMMENT、CRLF 顺序尝试。property 是 KEY、可选 SIGN 加必需 SEPARATOR、可选 VALUE。cleaner 是 CLEAR 和 KEY。LombokConfigPsiUtil 读相应 AST 子节点文本，SIGN 另 trim。LombokConfigUtil 只取文件直接子项，缺失给空数组。

## 入索引和逐层读取

1. 索引版本 15，依赖文件内容，限定 LombokConfigFileType。索引器先验证父目录及规范路径。非 LombokConfigFile 给空映射。extractValues 在 9 先遍历所有 cleaner，小写化键，49 以忽略大小写方式找 ConfigKey，已知项在 68 写其默认值。81 再遍历全部 property。缺值按空字符串处理，无符号 154 覆盖，带符号 168 读此前值或空，追加符号、值和分号后 196 回写。两轮间无原始交错次序。
2. createConfigMapResult 在 45 解析 stopBubbling，49 遍历**所有** ConfigKey。每项存可空值及同一个停止标志。序列化先写是否有值，若有用 EnumeratorStringDescriptor 写字符串，最后写停止标志。反向按此序读。
3. ConfigDiscovery 从所在文件转 originalFile。无文件给键默认值的单项集合。按文件缓存 ConcurrentFactoryMap，按键惰性求值。readProperty 在 31 查 alternative resolve 开关，普通路径用当前节点的非递归目录 scope 在 62 取索引值，84 取列表首个。替代路径在当前节点以相对路径找 lombok.config，经 Document 找 PSI。任一缺失给 null，成功则按该文件缓存同一建表算法的结果。
4. 标量从源文件 VirtualFile 本身开始逐级 getParent。首个非 null 值立即胜出，值为 null 且 stopBubbling 才中止，未找到使用默认。集合也从内向外收集，67 值为 null 才在 75 判断停止标志。**同层有值即收集并继续向上**。107 反转层序，161 按分号拆。加号在 214 先移除已有项，224 追加到尾，减号在 251 删除，不带符号的片段不参与增删。
5. 两种文件缓存均依赖 CONFIG_CHANGE_TRACKER。LombokConfigChangeListener.prepareChange 逐事件检查取消，非空文件名以 lombok.config 结尾且按文件名推得对应文件类型才返回 applier。beforeVfsChange 增加从 1 开始的共享原子计数。

Rust `76d1a4b` 的 `crates/java/src/lombok/naming.rs` 中 Names::for_field 的 scopes 仅含字段与直接 owner，显式空 prefix 数组保留原名。title 和 property 以 Rust char 大小写转换。外层类继承、配置层次、候选名集合及 Java UTF-16 char 行为需保留独立核对。这里只查到 FileBasedIndex 调用点及插件本身的索引契约。
