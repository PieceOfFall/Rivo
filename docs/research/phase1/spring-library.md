# Spring 项目标记与模块版本

IU-263.8311.190。按 REA 清单核对 SpringLibraryUtil、JavaLibraryUtil、JavaLibraryHolder、Libraries、JarUtil 及 util_rt 中的 VersionComparatorUtil。`SpringAutowiredFieldsWarningInspection.isEnabledForModule` 在偏移 8 要求 V_4_3。`SpringSemContributor.isAvailable` 只调用项目级 hasSpringLibrary。这两个条件还可分别被其他 Spring 规则使用。

## 项目级库集合

1. `SpringLibraryUtil.isAtLeastVersion` 拒绝空或 disposed 模块，21 先查项目。hasSpringLibrary(project) 先检查取消，14 用 `org.springframework:spring-core` 查 JavaLibraryUtil.hasLibraryJar。空、已释放或默认项目返回 false。38 检查当前读权限，47 可读时 getProjectLibraries，55 否则 getProjectLibrariesOrNull，后者无值当次为 false。
2. JavaLibraryHolder 持有 volatile Deferred，构造时及根变化时通过 produceRecalculation 设置 Default 调度器上的 LAZY 异步读操作。ModuleRootListener 在更换后用 NewRootsArrived 取消旧任务。getLibraries 断言读权限，12 start，19 已完成才在 29 直接读结果。未完成或捕获 CancellationException 则 40 同步 doComputeLibraries，装入已完成的 Deferred 并取消捕获的旧任务。getLibrariesOrNull 同样启动，未完成或取消给 null，不走同步计算。其他异常没有在这两个捕获点吞掉。
3. doComputeLibraries 在 11 以项目 OrderEnumerator 及 collectFiles=true 调 fillLibraries，递归逐库。getMavenCoordinates 若是 LibraryEx 且属性实现 LibraryWithMavenCoordinatesProperties，直接取属性结果。否则先查取消，从库名第一个 `: ` 之后按冒号切分，至少三段时用首段、次段、最后一段作 group、artifact、version 并 intern，缺失无坐标。对存在的坐标记 `group:artifact`，新键检查取消。
4. 同时只有 LibraryEx 且属性缺失或为 RepositoryLibraryProperties 时尝试 collectFiles，只有无坐标或 CLASSES 根数大于一才遍历。限 jar 协议。去文件扩展名后按顺序各去一次 `processed_`、`header_` 前缀。总是写净名到净名，再找第一个后接十进制数字的连字符，若有也写它前面的部分到净名，后写覆盖旧值。最终集合及表都做不可变拷贝。
5. Libraries.contains 在 13 先查完整坐标。失败且文件名表非空时 38 按首个冒号后缀取 artifact，53 查表，70 仍要求净名与 artifact 完全相等，或以 artifact 加连字符开头且下一字符为十进制数字。该分支不再比 group。

## 模块实际版本

* 项目标记成立，30 取 getCachedSpringVersion，排除已释放模块、默认项目。模块上的 CachedValue 只把 ProjectRootManager 实例作为显式依赖。计算函数在 6 调 `JavaLibraryUtil.getLibraryVersion(module, "org.springframework:spring-core", Spring-Version)`，11 映射到最高匹配枚举。结果缺失使检查关闭。
* 版本方法 25 读取 ExternalSystemModulePropertyManager 的 externalSystemId。null 或严格等于 Blaze 在 39 走 JPS，否则 45 走外部系统。两者都按模块 OrderEnumerator 递归库的原顺序，不能取最高版本代替第一个命中项。
* JPS 取冒号后的 artifact，逐库 CLASSES 根。回调 42、46 同上净名匹配。localJarFile 只接收 jar 协议和含 `!/` 的路径，以首个分隔符前路径为本地文件。72 取清单主节 Implementation-Version，null 且有额外属性名才于 89 读 Spring-Version。任一非 null 立刻停止，均缺失继续找。JarUtil.getJarAttributeImpl 要求可读，以 JarFile 取 manifest 和主属性，无清单、不可读、IOException 都给 null，IO 异常记录 debug。关闭异常按 try-with-resources 处理。
* 外部系统回调 1 取上述 MavenCoordinates，只比较 group 和 artifact 拼出的完整坐标。命中在 35 取 version 并停止，不检查 JAR 文件名或清单。

## 版本比较

getHighestMatchingVersion 将枚举反序，依次为 7.0、6.0、5.3、5.2、5.1、5.0、4.3、4.2、2.5、ANY 的 1.0。取首个 `VersionComparatorUtil.compare(枚举版本, 库版本, SPRING_TOKEN_PRIORITIZER) <= 0`，全不满足为空。最后 SpringVersion.isAtLeast 对 ANY 直接通过，其余在两个枚举对应的数字版本上用 StringUtil.compareVersionNumbers 大于等于零判定。

* VersionComparatorUtil.compare 把 null 放在非 null 前，英文小写，trim，以括号、点、下划线、连字符、分号、冒号、斜线、逗号、空格、加号、波浪号分隔，再在每段中切分连续数字与非数字。58 在短侧尾部补 null。lookup 对 null、空、全零给 _WS，其余先匹配非下划线开头的枚举名，余下全数字为 _DIGITS，其他 _WORD。
* 112、120 比较优先级，小者在前。SpringLibraryUtil 的匿名 TokenPrioritizer 把 M、SNAP、SNAPSHOT、RC 全改为 65。其余 EAP/PRE/PREVIEW 为 25，ALPHA/A 为 30，BETA/BETTA/B 为 40，_WS 为 60，SP 为 70，REL/RELEASE/R/FINAL 为 80，_WORD 为 90，_DIGITS 为 100，BUNDLED 为 666。按此分支静态推导，4.3.RC1 对 4.3 过线，4.3.BETA1 不过线。
* 同级时仅 _WORD 在 150 用字符串比较，_DIGITS 在 170 用 compareNumbers。先同时去双方共有的前导零，剩下单侧以零开头则它更小，再按长度、字典顺序比较。不把任意长数字转为定宽整数。首个非零结果决定次序，全同为零。

## Rust 对照

`crates/classpath/src/checks/library.rs` 的 artifact、versions 和 spring_version 对当前源集归档做了名称裁剪、主节读取和按目录缓存。Implementation-Version 同样优先，解析另有 UTF-8、256 字节等条件。`has_project_library` 对其他模块的补找限定 Idea 模型。`crates/inspect/src/source.rs` 进入 `spring::inspect` 后直接依赖 `spring::version`，后者只按点和连字符取两段 u32，次段失败作零。未见上述坐标优先路径、预发布比较及同样的项目级读权限分支。实际模块来源、库顺序和根的刷新仍受[模块模型](module-order.md)影响。未启动外部构建或回放。
