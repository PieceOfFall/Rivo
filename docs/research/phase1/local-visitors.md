# 哪些 PSI 节点会进入检查器

IU-263.8311.190。调用位置见[会话与回调](local-execution.md)。检查器先后受两种历史数据影响，真正到达 visitor 的节点还受类型约束。下面的偏移是 JVM 方法内位置。

## 哪些类型被接受

InspectionVisitorOptimizer 初始化时读取 ide.optimize.inspection.visitors 和单元测试状态。lib/util-8.jar 中 misc/registry.properties 默认开启。关闭时直接给共享的 ALL_ELEMENTS_VISIT_LIST，其值是只含 PsiElement.class 的列表。

* HintedPsiElementVisitor 在 getAcceptingPsiTypes 的 39 自报类型。空列表或 110 检出其中包含 PsiElement 时，规范为共享的全访问列表。测试模式还反查反射结果，若未覆盖通用 PsiElement 处理且列表不相等则记错。普通运行不要求额外比对。
* 无提示时 141 查 VISITOR_TYPES 这个 ClassValue。内部类 $2 在 16 取 BasicInspectionVisitorBean.getVisitorClasses。该服务按声明的 class 名建立集合并缓存，EP 变化清空该集合。本构建 inspection.basicVisitor 有 16 个声明，Java 路径包括 JavaElementVisitor 和 com.siyeh.ig.BaseInspectionVisitor。
* 从实际类沿 superclass 向上查。走到 PsiElementVisitor 在 32–50 返回共享全访问列表。遇到已登记的基础类在 60 停止，**不查它自己声明的方法**。其余类在 73 取 getDeclaredMethods，102–152 仅收参数个数为 1、名字以 visit 开头、public、非 abstract、非 static 的方法。157、167 直接收参数类型，没有再验证声明的返回值或去重。若类型恰是 PsiElement 就提前选择共享全访问列表。某一级实现 HintedPsiElementVisitor 时在查完该层后 193 停。其余结果为收集类型的只读副本。此处可以产生空列表，和提示接口返回空列表的处理不同。

## 从类型到实际节点

每个上下文的 inside 与 outside 各建一次优化器。关闭开关用空映射。开启时 32 建 IdentityHashMap，先按批内具体运行类去重，91 经 SELF_AND_SUPERS 取具体类、非 Object 的所有父类及递归接口。筛除的基础类型在本版包括 UserDataHolder、UserDataHolderBase、UserDataHolderEx、CompositePsiElement、StubBasedPsiElementBase、ASTNode、ReparseableASTNode、ElementBase、Cloneable、Iconable、Serializable、PomTarget、Queryable、Navigatable、AtomicReference、NavigationItem、NavigatablePsiElement、PsiElementBase、TreeElement、LeafElement、ASTDelegatePsiElement。

127 为每个保留父类型建立可访问的具体类型列表。键本身若是非抽象具体类先加入自身，随后再加本批实际元素类。最终选择只有一种类型时用 Set.copyOf，多种类型取非空集合的并集，没有命中可返回 null。clearCache 在 3 清 SELF_AND_SUPERS，ClearableClassValue 通过弱键表逐类 remove 再清表。该方法没有清 VISITOR_TYPES。

acceptElements 的 31 比较是否为**同一全访问列表对象**。全访时每个节点 61 查取消、67 交给消费者。其余情况 83 算接受类集合，null 或空直接返回。134、139 按节点具体 Class 查集合，只有命中才在 147 查取消、153 消费。不会按类型分组重排节点。默认文件访问器提示 PsiFile，由这套规则选出实际文件实现类。

## 按历史高亮调整 inside

HighlightInfoUpdaterImpl.getData 先经 PsiDocumentManagerBase.getTopLevelDocument 找顶层文档。VISITED_PSI_ELEMENTS 是文档上的并发软引用表，putUserDataIfAbsent 初始化。键为 FileViewProvider，普通视图比较同一性，两个注入视图比较各自 Document.equals，散列函数取 provider.hashCode。每个视图下面有工具 ID 到 ToolHighlights 的并发表。每工具再持有节点到旧高亮列表的软引用表和三个延迟，初始全零。

sortByPsiElementFertility 的 33 查文件表，62 按工具短名取 ToolHighlights。缺数据原序返回。内部重载逐项查取消，93 查节点旧列表，为 null 才进普通队列。其余在 127 算最大严重度，以 INFORMATION 为下界，逐项比较。164 对有历史的节点稳定降序排列，再追加其他元素，返回只读列表。只有 inside 使用此序，outside 不走这个方法。

## 按首个问题的延迟调整工具

InspectionProfilerDataHolder.sortByLatencies 对 init 做 List.sort，用包装器短名查文件表。表为空或两项都缺失视为相等，只有一项有历史时该项提前。两个都有历史时 ToolLatencies.compareLatencies 依次在 16、34、52 按错误、警告、其他比较，首次非零结果决定顺序。每一维 cmp 将 0 当作 Long.MAX_VALUE，非零从小到大。相等时保留原上下文顺序。

InspectionRunner 在并发处理返回后，只看排完序的 init 首项是否 runForWholeFile。列表空时这个判定为假。onTheFly 且首项不是整文件时 344 调 saveStats。仅真实文件视图参与。每一维使用 `max(0, 该级首次报告时间 − 创建时间)`，没有使用检查结束总时长。HighlightInfoUpdaterImpl.saveLatencies 还要求已有工具表和已有工具条目。144、160、176 分别合并，两边都非零取较小值，否则求和。缺失条目不会由这个保存操作创建。

主检查回调用 HighlightInfoUpdater.EMPTY，它的 psiElementVisited 不写普通编辑器高亮。runner 调以上静态查询并单独获取项目服务。不能由 EMPTY 推断历史一定为空，也不能由 saveStats 被调用推断本次能写出历史。该排序作用于遍历和调度，完成批次的并发先后还需看 JobLauncher。

Rust 对照 `76d1a4b` 的 `crates/inspect/src/lib.rs`、`crates/inspect/src/source.rs` 和 `crates/inspect/src/profile.rs`。当前按源文件组织检查。在上述路径未见 PSI 类型提示筛选、视图历史以及按严重度分别记录首个报告延迟的调度。此处未测时间或更改执行策略。
