# 任务执行和注入文件局部检查

IU-263.8311.190。InspectionRunner.lambda$inspect$7 在 274 把主文件的 [init 上下文](local-execution.md) 交给 JobLauncher.processConcurrentlyAsync。另传的 runWhileForking 内部启动注入检查。外层[主检查](main-passes.md)和本层共享并发原语，处理 false 的方式不同。

## 调用线程做什么

JobLauncherImpl.processConcurrentlyAsync 在 24 检查全局进度，缺失抛 IllegalStateException。44 试 processImmediatelyIfTooFew。只有任务数大于 1、JobSchedulerImpl 返回的 ForkJoinPool 公共池并行度大于 1 且没有写权限，才走下一分支。

* 直接执行时，processImmediatelyIfTooFew 在 49 **先调 runWhileForking**，84 才逐项处理宿主，false 即停。即使 init 为空，49 也会执行。只要外层包装器集合进入了 inspect，不能因过滤后没有宿主上下文就跳过注入检查。
* 并行执行时，按需包装优先级，95 继承索引访问类型，112 取并行度 P。块长 C 为 `max(1, floor(N/P))`，块数 `floor(N/C)`，从尾到头分配，余量并入第一块。记录调用线程的读权限及 impatient 状态，建立 SensitiveProgressWrapper。310 逐块 fork，321 **立即**执行 runWhileForking。326 才重置线程上下文，342 遍历各块协助运行，358 再等每块结束。等待中检查取消，以 1 毫秒为单位尝试 quietlyJoin，最后 get 取得任务异常。
* InspectionRunner 的 lambda$inspect$10 首先在 2 进入统计上报条件（需允许统计）。这个时点不保证所有普通检查都已结束。9、16 要求检查注入的开关为真且 InjectionUtils.shouldInspectInjectedFiles 通过。后者只在文件用户数据 INSPECT_INJECTED_FILES 为 Boolean.FALSE 时拒绝。28 从**传给 runner 的全部包装器**过滤掉 runForWholeFile，37 拼接受限范围内 inside 与 outside，52 调 getInjectedWithHosts。

## 抢占、异常和补做

ApplierCompleter 的每个块有子线程上下文、半开区间和完成计数，共用 processed 布尔数组、异常原子引用和未取得读锁的列表。worker 执行本块再从下一块开始循环协助其他块，调用线程可并行处理相同区间。processArray 的 15 应用子上下文，35 逐项查取消，41 的 unqueue 用 VarHandle.compareAndSet(false,true) 领取。只有成功者才在 50 处理。processArrayItem 在正常和异常出口 24、36 都增加完成数。处理器返回 false 时 60 抛 ComputationAbortedException。领取标记不因抛异常而回滚。

wrapAndRun 必要时用 impatient reader，当前进度不相同则在指定进度下运行。要求读权限时 tryRunReadAction 失败就将该任务记到 failedSubTasks。execAll 和 helpAll 各有单独的 IndexNotReadyException 捕获分支，直接离开本次调用。其他 Throwable 累计后取消进度并抛出。moreImportant 有两个非空异常时保留已有非取消异常，已有为 ProcessCanceledException 时以新异常替换。

JobLauncherImpl.safeIterate 识别任务主动终止和 ExecutionException 包装的原因。主动终止可返回 false，CannotRunReadActionException 重抛。其他取消先在 434、439 查外层和当前取消，再检查已存异常，确实无异常可抛才返回 false。正常尾部 483 处理 failedSubTasks 的副本，重置线程上下文、逐项查取消，必要时在 runReadAction 内执行剩余区间。此时捕获主动终止将结果置 false。InspectionRunner 主任务的 277、284 把 false 转成取消，getInjectedWithHosts 在 100 不消费嵌套 launcher 的布尔值，仍会继续执行 115。异常则按调用栈传播。

## 对哪个注入文件执行

1. getInjectedWithHosts 创建同步的自定义键表。在每个候选节点 31 调 enumerateEx(element,宿主文件,false)。回调 4 以注入 PSI 文件作键、当前节点作值执行 put。仅此前值为 null 时在 69 立即用这个节点调 injectedFound。之后等价键还会改写表中值，不能用最后留在表中的宿主反推首次调用的抑制上下文。
2. InspectionRunner$1.hashCode 对文件为空、非 VirtualFileWindow 或其 delegate 为空时给 0。其他用虚拟窗口自身的 hashCode 乘 37 加首个宿主范围的 Objects.hashCode。equals 先处理空和同一对象。两者都是窗口时要求 delegate 相等、全部 getHostRanges 按顺序 Arrays.equals。其他比较虚拟文件。枚举返回后将表的所有键追加到 injectedFragments，包含先入表后被 shouldInspect 拦截的候选。
3. injectedFound 再检查注入文件的高亮级别。DocumentWindow 在 117 和 133 分别把**原宿主优先范围**两端映射到注入坐标。144 只要求 `0 ≤ start ≤ end`，非法或文档类型不符则取 EMPTY_RANGE。子 runner 限制范围取注入全文，289 关闭再查注入，保留 onTheFly、dumb、进度、抑制、profile 和抑制表。335、338、345 传父会话最低级别，允许冗余抑制检查，复用父级启用谓词及结束回调，354 将返回的上下文加入同步列表。

## 先抑制，再生成宿主高亮

applyInjectedDescriptor 在忽略抑制时按列表倒序遍历。166 首次才计算工具对本次宿主节点的抑制。宿主未抑制且描述符元素存在时还在 197 查该元素。任一为真都在 208 将**宿主**按主 ID、不同的备选 ID 和合并规则的 suppressIds 记录，214 从待提交批次去掉本项。onTheFly 时 268 即使列表为空也继续调用外层增量回调。后者还有基于实际报告工具的抑制和过滤。

LocalInspectionsPass.injectToHost 的 89 从原高亮字段范围取所有可编辑交集，131 逐段 injectedToHost。157、165 以原类型和换算位置建新 builder，仅显式补描述和转义后的提示。宿主结果非空或原本就零长时才在 242 注册修复，非空项被映为零长时直接略去整项。247 无条件创建，256 标记注入，266 复制工具 ID，273 写组号 -6，280 送出。这里没有[注入高亮 pass](injected-highlighting.md)的行末加一和逐个修复范围交集步骤。

Rust 对照 `76d1a4b` 的 `crates/inspect/src/lib.rs` 和 `crates/java/src/resolve/injected.rs`。两种检查的窗口等价、抑制锚点、零长处理和提交次序需要分别保存，才能判断聚合结果。此处不据并发分支推断某次实际执行的先后。
