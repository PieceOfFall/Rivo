# 配置脚本如何接管当前检查方案

IU-263.8311.190。`plugins/configurationScript/lib/configurationScript.jar` 声明项目服务 InspectionProjectProfileManager 的 overrides=true 实现 ExternallyConfigurableProjectInspectionProfileManager。这里按该实现被加载时分析。基类的选择见[项目与应用方案](profile-selection.md)。单凭发行包里有插件，无法判定某会话必然经过此分支。

## 项目根、文件与 YAML

* 构造时先调项目管理器基类，创建 `profileFromFile`，向项目的 ConfigurationFileManager 注册可清理值。getCurrentProfile 在 4 读这个值，缺失才在 16 调 super。getProfiles 在有值时只给单元素列表，缺时走基类。没有覆写按名 getProfile 的普通回路。
* `ConfigurationFileManager.yamlData$lambda$0` 先问 TrustedProjects.isProjectTrusted，未信任直接返回 null。无 project.basePath 也返回 null。代码把 basePath 直接交给 Path.of，局部变量名 projectIdeaDir 不意味着追加 `.idea`。
* `ConfigurationFileManagerKt.findConfigurationFile` 在 1、3 先拼 `intellij.yaml`，15 File.exists 为假时才在 22、24 改用 `intellij.yml`。readProjectConfigurationFile 在 32 再确认存在，53 打开流，用 UTF-8 和 8192 的缓冲读入，116 调 doRead。前者存在但打不开、解析失败或根节点类型不对时没有再试后者。NoSuchFileException 返回 null，其他 Throwable 在 134 记录错误，若记录返回则返回 null。
* doRead 以 setUseMarks(false) 和 FailsafeSchema 配置 SnakeYAML Engine，用 StreamReader、ParserImpl、Composer.getSingleNode。只取 MappingNode，关闭 reader 保留原异常。findValueNode 把 MappingNode 的 tuple 列表交给 DomKt.findValueNodeByPath。按点分段，只比较 ScalarNode 键的精确值，途中须为 MappingNode。最后一个匹配键直接交给过滤器，MappingNodeTypeFilter 要求映射，ListNodeTypeFilter 要求 SequenceNode，否则返回 null。

## 新建的方案

1. `profileFromFile$lambda$0` 在 9 要求根键 `inspections` 为映射。缺失返回 null，有映射即使为空也进入构造。23、30 分别读 enable 和 disable 列表。另遍历映射里的 scalar 键 disableAll，只对 scalar 值在 156 执行 Boolean.parseBoolean。初值为 false，按遍历后一次合格赋值为准。
2. 176、186 新建名为 `intellij configuration file` 的 InspectionProfileImpl，使用应用 InspectionToolRegistrar，manager 传当前项目服务。这里没有从同名 XML 或父类当前方案 copyFrom。
3. disableAll 为真时，199 取 `getInspectionTools(null)`，按短名在 241 逐项 `setToolEnabled(...,false,project,false)`。250 又调用 disableAllTools，再按工具列表走带默认事件的禁用重载。两次调用的通知语义不同。
4. 若有 enable 列表，270 先启用。若有 disable 列表，297 再禁用，因而同名项后者生效。updateTools 只处理 ScalarNode，51 传原始字符串、目标布尔、项目和 fireEvents=false。`InspectionProfileImpl.getTools` 以 Objects.requireNonNull 要求查到对应短名，未知键存在异常出口，此处没有局部 catch。
5. `InspectionProfileImpl.setToolEnabled` 启用时若总开关和默认状态已都开启就跳过，其余情况把两者都打开。禁用时始终关总开关，仅当 getNonDefaultTools() 为 null 同时关默认状态。实际进入这段操作后令 schemeState 为 POSSIBLY_CHANGED，fireEvents 为真才通知 profile manager。默认状态、总开关和非默认作用域必须分别保留。

## 内存和失效

`SynchronizedClearableLazy.getValue` 的 Fernflower 输出缺方法体。对同一 class 读取 javap，4 先取 AtomicReference，10 与未初始化哨兵比较，已初始化直接返回，**null 也能缓存**。21 进入对象监视器，35 走 updateAndGet，内部 lambda 在 2 复查哨兵，仅未初始化才在 16 调 initializer。正常与异常路径在 41、48 释放监视器。drop 用 getAndSet 换回哨兵。

ConfigurationFileManager 把 yamlData 及外部方案的 drop 回调存入并发列表。构造时项目未信任会注册一次性信任回调。取得信任后清理全部值。另在项目消息总线上监听 VFS_CHANGES。`ConfigurationFileManager$addFileListener$1.after` 跳过复制、创建目录、无关联文件等情况，创建文件检查 childName，其他事件取当前文件的 nameSequence。前缀 `intellij.`、精确总长度以及 yaml、yml、json 中的一个后缀匹配才在 113 清全部、116 回到下一事件。这里没有核对父目录，json 可以触发失效，但上面的文件选择只尝试 yaml 和 yml。

Rivo 的 `crates/inspect/src/profile.rs` 读取 XML 目录时没有这一项目服务分支。静态结论限定在检查方案的来源和选项写入。信任来源另见[初始化器的信任条件](initializer-trust.md)，各工具初始化后怎样处理作用域和设置还需继续核对。
