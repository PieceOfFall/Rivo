# 外部 JavaDoc 候选 URL 和归档路径

IU-263.8311.190，接 [Java 文档目标](symbol-entry.md)。REA 读取 JavaDocumentationProvider、JavaModuleExternalPathsImpl、JavadocOrderRootType、PlatformDocumentationUtil、BuiltInWebBrowserUrlProviderKt、WebServerPathToFileManager、PathInfo、四种 WebServerRootsProvider 和对应 Kotlin 顶层函数。仅分析文档来源，未启动服务或读取外部页面。

## 声明到 URL

`JavaDocumentationProvider.getExternalJavaDocUrl` 保留候选顺序，最后非空列表逐条 FileUtil.toSystemIndependentName，否则给 null。

| 目标 | 形成路径的条件与顺序 |
|---|---|
| 类 | 要有全名、PsiJavaFile、原文件的虚拟文件。非空包中的隐式类拒绝。全名长度大于包名长度才生成。包名的点换斜杠，后接包之后的完整类名和 .html，嵌套类间的点保留。默认包直接用全名 |
| 字段 | 所属类每条 URL 后追加井号和字段名 |
| 方法 | 外层按[首选语言级别和兼容签名](javadoc-links.md)迭代，内层遍历所属类 URL，井号后追加该签名 |
| 包、目录 | 目录先经 JavaDirectoryService 转包。包名的点换斜杠再接 `/package-summary.html`，按 getDirectories 顺序寻找首个非 null 列表，未合并其余目录 |
| 其他 | 本方法无 URL |

`findUrlForVirtualFile` 的分支如下。

1. 10 按虚拟文件找模块。无模块且文件来自 JarFileSystem，55 经物理 JAR 再找模块。命中在 69、72 从 ModuleRootManager 的 JavaModuleExternalPaths 读文档 URLs，80 调 PlatformDocumentationUtil.getHttpRoots。有结果或 92 判定原虚拟文件不在库类中，直接返回，结果可以是 null。
2. 105 由 [JavaModuleGraphUtil](java-module-lookup.md) 查文件的 Java 模块描述符，存在则有一条备选相对路径，为模块名加斜杠再加原相对路径。getRoots 先在 31 枚举包含此文件的 SDK，按根类型名匹配。随后在 148 枚举包含它的库，按 LibraryBridgeImpl.Companion.toLibraryRootType 映射的根类型 ID 匹配。121、236 均跳过无法换成 VirtualFile 的 URL。这里没有另行去重。
3. 先遍历收集的归档根。要求与 JarFileSystem 单例相同，186 先按普通路径查，缺文件才在 205 试备选。命中 219 请内置 URL 生成器构造列表，首个非空列表就返回其 external form。某根普通文件存在但 URL 为空时继续下个根。
4. 再筛出与 HttpsFileSystem 单例相同的根，以协议和根路径重建 URL。若有备选且不以 `rt/` 开头，334 先加所有备选，再在 357 加所有普通路径结果。空列表给 null。普通 HTTP 与本地目录未进入这个特定的 HTTPS 筛选。

JavaPlugin.xml 注册 JavaModuleExternalPathsImpl 和 JavadocOrderRootType。根名 JAVADOC，SDK 名 javadocPath，旧名 javadocPathEntry，模块节点 javadoc-paths。readExternal 为存在 root 子节点的持久化根创建虚拟文件指针容器，读完换整张表。修改用拷贝提交，已有容器重设时先清空再按传入顺序加 URL，缺容器读出空数组。PlatformDocumentationUtil.getHttpRoots 逐项经 VirtualFileManager 查根，HttpFileSystem 的 getDocUrl 去末尾 `/index.html`、补斜杠再拼路径，其他文件系统要求 findFileByRelativePath 命中。无结果给 null。

## JAR 中的虚拟文件如何取得路径

`getBuiltInServerUrls(file,project,null)` 要先得到 PathInfo。WebServerPathToFileManager.getPathInfo(VirtualFile) 在 12 查缓存，31 取 org.jetbrains.webServerRootsProvider 的有序列表，按实现取第一个非空结果，121 回写。发行包有下列注册。中间两个只声明在 LastResortProvider 前，实际顺序要看加载后的扩展列表。

* intellij.platform.builtInServer.impl.xml 的 DefaultWebServerRootsProvider 在读操作内检查内容、库和排除状态。三者都不满足时只对 JAR 文件走 getInfoForDocJar。其余先找源码根，再找包含排除目录的内容根，再找类根。只有非库源码根允许另一条路径。库文件没有所属模块时取第一个模块级库条目的 owner 模块。
* JavaPlugin.xml 的 ArtifactWebServerRootsProvider 按产物迭代，要求输出为严格祖先。VcsExtensions.xml 的 VcsRootWebServerRootsProvider 要求 VCS 非空并且根是严格祖先。二者的反查分别经产物和 VCS 根，产物还受 searchInArtifacts 控制。
* LastResortWebServerRootsProvider 排最后。正向取项目基目录服务匹配的根，反向依次找各基目录下首个命中的文件。

getInfoForDocJar 尝试获取 JavadocOrderRootType，捕获 Throwable 时给 null。只查这一根类型，要求根是目标文件的祖先或自身。`DefaultWebServerRootsProviderKt.findInLibrariesAndSdk` 对每种根类型依次找项目库表、SDK、未释放模块的模块级库、全局库表。每层按原迭代次序取首个非空结果。

**SDK 分支的限制**。findInLibrariesAndSdk$findInProjectSdkOrInAll 先查项目 SDK。未找到在 42 取 getAllJdks，60 的 invokedynamic 对应 BootstrapMethods 11，目标为 lambda$4。该函数 2 的 if_acmpne 跳到 9 的 false，相同对象才在 5 返回 true。调用方 65 是 SequencesKt.filter。所以这一段实际只保留与项目 SDK 同一对象的项。与上游 findContainingSdks 的语义分开。

PathInfo 延迟计算路径。模块前缀仅在 IntelliJ 平台、模块名与项目名忽略大小写不等，且未匹配项目基路径时保留。库另加根名。主路径相对根计算，可选第二路径相对根的父目录，父目录缺失则回到根。有效端口取已绑定的自定义端口，否则取内置服务端口。按项目名和路径构造主 URL、可选第二 URL，端口与默认端口不同再同序加入默认端口版本。查询部分受服务访问设置和 WebBrowserManager 的重载模式影响，记录不保存实际连接信息。

## 从内置文档路径回到文件

默认 PathQuery 查库和产物，useVfs 为假。`getPathInfo(String,…)` 在 17、34 检查路径正缓存及有效性。路径型记录查文件是否存在，虚拟文件型查 isValid。45 短缓存为 false 时返回 null。65 按同一扩展列表取首个非空，带 VirtualFile 的结果还回填反向表。允许缓存时有效命中 94 存正表，其他 111 记短期失败。最后 getOrResolveVirtualFile 可把本地路径转成 VirtualFile。

默认提供器解析带模块前缀的路径时先尝试对应未释放模块的 SOURCE、CONTENT、EXCLUDED，再试它的模块级库。未命中按根类型、模块顺序尝试无前缀路径。开启 VFS 时可用最上层目录索引缩小根集合。启用库搜索后，短缓存没有否定 config.json 时先查同根配置与 index.html，最后按库根名和内部相对路径找库。根名匹配忽略大小写，依次尝试 JAVADOC、DOCUMENTATION、SOURCES、CLASSES，取不到 JAVADOC 类型则从第二项开始。JAR 的文件定位走 VirtualFile.findFileByRelativePath。没有路径时另查索引文件。

四个缓存上限均为 16384，按最近访问过期。路径到信息、父目录到候选根各 10 分钟，VirtualFile 到信息 11 分钟，短缓存 5 秒。模块根、附加库根、非内容类文件事件触发全部清空。纯内容变更要有提供器声明相关才清空。

Rivo 对照 `crates/classpath/src/sdk_docs/{mod,availability,links}.rs` 和 `crates/engine/src/tools/code/navigation.rs`。SDK 的本地注释与 HTML 相对链接解析有独立来源。当前文档分支未见按模块指针、附加文档根与上述候选顺序获取外部正文的同构路径。有效端口、库表顺序、可用根和缓存命中不能从注册表推定。
