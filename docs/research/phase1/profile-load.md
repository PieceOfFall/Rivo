# 检查方案加载与同名选择

IU-263.8311.190。沿[当前 profile](profile-selection.md)的 `SchemeManager.loadSchemes` 追到真实实现。项目和应用都使用 InspectionProfileProcessor 的 LazySchemeProcessor 分支。SchemeManagerFactoryBase 对应 class 用 CFR 与 javap 复核，其他方法对照 IDE 反编译器与 javap。

## 目录和流

* `SchemeManagerFactoryBase.create` 在 35 检查路径。显式 StreamProvider 非空且 52 isApplicable 为真才不建文件变更订阅器，否则 65 建立。随后在没有显式 provider 时 85 至 101 才读 component manager 的存储流提供器。缺显式目录时 123 从工厂生成目录，156 构造 SchemeManagerImpl，自动保存打开时 172 加入管理列表。
* ProjectSchemeManagerFactory 对默认项目给 `__not_existent_path__`。有 directoryStorePath 时在它下面 resolve inspectionProfiles，其他情况取项目存储的 basePath 或项目自己的 basePath，末级用 `.inspectionProfiles`。ApplicationSchemeManagerFactory 在 `$ROOT_CONFIG$` 下 resolve inspection。项目显式用 OLD_NAME_CONVERTER，应用用默认 CURRENT_NAME_CONVERTER。两者保存文件名时分别调用 FileUtil.sanitizeFileName(name,true/false)。`SchemeManagerImpl` 用转换器与 OLD 的相等性决定 isOldSchemeNaming。
* `loadSchemes` 在 6 要求 isLoadingSchemes.compareAndSet(false,true)，重入抛 IllegalStateException。26 创建 isDuringLoad=true 的 loader。62 先尝试 provider.processChildren，传 canRead 过滤器。逐项调用 loadScheme，成功且 readOnly 时以方案键保存同一对象到只读表。只有 provider 返回 true 才完全跳过目录枚举。
* 90 用 Files.newDirectoryStream，无独立字典序排序。175 的 canRead 对检查方案按忽略大小写的 .xml 后缀和 lazy processor.isSchemeFile 判断。项目再排除精确的 profiles_settings.xml。193、203 读取整文件并传入 loader。目录误匹配的 FileSystemException 仅在 Files.isDirectory 成立时吞掉。目录缺失可以继续。单项读取无论来自流还是目录均让取消及控制流异常穿透，其他异常进入错误日志，目录流在 finally 关闭。413、425 对成功和异常路径都清加载标志。

## IPR 的顺序

SchemeManagerIprProvider.load 用 profile 子标签。状态缺失则写锁内清表。否则按原子元素顺序跳过空节点，先问可选 keyGetter，再取 name 属性，缺失才逐个读直接子 option 的 myName 值。这一循环未提前 break。名字非空时 sanitizeFileName(name,false) 加 .xml，交 UniqueNameGenerator，再把子树序列化为字节放入 LinkedHashMap。项目传入的 comparator 是 null，写锁内换入此有序表并增加修改计数。

processChildren 在读锁下按 entrySet 顺序调用 filter，命中给处理函数传名称、ByteArrayInputStream 和 readOnly=false。处理函数返回 false 即停，processChildren 自身返回 true。写回 writeState 另将名字排序再读回 XML。其写回顺序与内存中首次加载的先后要分开。

## 文件名不等于方案键

1. SchemeLoader 先复制旧列表、首个新项的下标及按对象身份记录的外部信息。`loadScheme` 算出扩展名和 stem。已列入本轮待删文件的名字在 38 警告跳过。lazy 分支优先使用传入的 bytes，否则读取输入流。
2. 138 调 `SchemeLoaderKt.readSchemeNameFromXml`。逐事件寻找首个开始元素。旧命名规则下额外跳过 component 开始标签。profile 以及旧命名下的 copyright 在 78 走 findName。inspections 在 98 先取 profile_name，缺失才在 112 走 findName。configuration 在 132 读 name。findName 读后续事件直到文档结束或首个 option 且 name 等于 myName，读它的 value，不限直接子级。
3. 仅当上一步为 null，183 才调 lazy processor.getSchemeKey(attributeProvider,stem)。项目用 LazySchemeProcessor 的默认 name 属性，应用匿名处理器返回 stem。仍为 null 则 193 走 nameIsMissed 异常。在 207 交给 checkExisting 的是此时的键。对已经构造的方案，SchemeProcessor.getSchemeKey(scheme) 调用 getName。
4. 223、238 创建 ExternalInfo 和保存原始字节的 SchemeDataHolderImpl，261 调 createScheme，普通加载默认非 bundled。记录外部信息，取消该文件的待删标记，415 把新对象追加到列表。此处只为取名做流式解析，完整配置在 holder.read 用 JDOMUtil.load(bytes) 再读。ProcessCanceledException 原样抛出，其他 Exception 包成带文件名的 RuntimeException。updateDigest 读序列化后的 Element 做 hashElement，缺值写零。

## 同名冲突与发布

`SchemeLoader.checkExisting` 在 63 按 processor 键顺序找首项。没有同名项就接受。

1. 134 比较只读方案表中的值与已有对象的身份。同一对象就从本轮列表撤掉旧项，若它位于新增区之前则把 newSchemesOffset 减一，允许覆盖。
2. 否则，已有项可外部化、能取得 external info、旧扩展名不等于当前目标扩展名时，移除身份映射、247 记录旧文件待删、撤出旧项并相应更新下标，接受新项。
3. 否则拒绝新项。如果新文件的扩展不是目标扩展，且 306 判断已有项与其 stem 相同，则把新文件列为待删，否则 375 记同名警告。待删集合用于后续持久化。检查方案默认扩展为 .xml，不能将通用的扩展迁移一概算作普通同名覆盖。

`apply` 断言只执行一次，归并待删清单。157、169 用 newSchemesOffset 取出新项子列表，再把全部项转成 copy-on-write 列表，外部信息转成并发身份表。200 `SchemeListManager.replaceSchemeList` 对旧表做 compareAndSet，期间被替换则抛 IllegalStateException，成功增加修改计数。204 只有非整批加载才在 250 对新增子列表调 onSchemeAdded。

loadSchemes 在 337 调 apply，374 按子列表顺序尝试处理 pending 的当前方案名，首次命中停止，392 有订阅器才安装。reload 先 beforeReloaded，清掉除 NON_PERSISTENT 以外的运行时方案，命中 active 时保留 pending 名称并清 active，移出只读表、逐项回调 onSchemeDeleted，随后 loadSchemes 并 reloaded。增量更新另见[配置文件变动](profile-reload.md)。

`crates/inspect/src/profile.rs` 的 Profile::read 对文件名作下划线与空格转换，并限制小写 xml 后缀。不能由此还原 XML 内的方案键、旧命名、同名覆盖和 IPR 输入顺序。这里记录读取一侧的静态语义，不推定具体机器上的目录遍历次序或插件的实装状态。
