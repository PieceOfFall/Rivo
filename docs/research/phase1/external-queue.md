# 外部检查如何排队、替换与完成

IU-263.8311.190。承接[主检查](main-passes.md)的 ExternalToolPass。偏移对应同版字节码。MergingUpdateQueue.queue 的反编译方法体不完整，以下以 javap 的分支和异常表为准。这里只看这个调用点触发的队列，不执行外部程序。

## 入队及相等性

1. ExternalAnnotatorManager.getInstance 是应用级服务。构造 ExternalActivitiesQueue 时延迟 300 毫秒，初始激活，模态 ANY_COMPONENT，父 disposable 是此管理器，没有激活组件，executeInDispatchThread=false 选 POOLED_THREAD。构造 SingleAlarm 并注册释放关系。usePassThroughInUnitTestMode 在没有应用或单测模式下直通。
2. ExternalToolPass$1 调 Update(file)。默认不在写动作，优先级 999。ComparableObject.Impl 以只含此 PSI 文件的数组为身份。ComparableObjectCheck.equals 先判断同一对象，要求对方实现 ComparableObject 且数组非空，以 Arrays.deepEquals 比较。非空数组的散列从 0 开始，每项乘 29 加对象散列，null 加 239。这里未使用请求 ID、修改戳或磁盘路径作为独立键。
3. MergingUpdateQueue.queue 在 8 若已释放直接返回，不进入拒绝回调。27 直通模式直接运行。普通模式 43 读激活状态，64 锁 scheduledUpdates。76 询问 eatThisOrOthers。相同优先级已有相等键时直接进入替换路径。否则扫描已有项，旧项能 canEat 新项则拒绝新项，反向成立则移除旧项并待拒绝。此处 Update 的 canEat 默认 false。
4. 激活且原队列空时 114 restartTimer。123 调 put，按优先级分桶，桶内为 LinkedHashMap。put 在 33 移除相等旧键，46 追加新键值对，旧对象存在且与新对象身份不同时 65 标为 processed，71 加入待拒绝列表。同一对象重新入队也会移到尾部。127 的 restartOnAdd 默认 false，本管理器没有打开。因此普通追加不逐次把截止时刻推迟 300 毫秒。
5. 退出监视器以后 247 或异常路径 357 逐个 setRejected。尝试完整个拒绝列表再由 CompoundRuntimeException.throwIfNotEmpty 处理异常。旧任务若已被取出执行，不在待处理表里，不适用上述替换。

## 定时执行

* restart 在 74 调 SingleAlarm.scheduleTask 的 Kotlin 默认桥，掩码 4 令 cancelCurrent=true。alarm 在未释放时持锁读 currentJob，取消旧作业，启动新作业。协程经互斥锁、等待前序作业、延迟和挂起回调执行。完成钩子只在 currentJob 仍是自身时清空它。
* MergingUpdateQueue$restart$1.invokeSuspend 在暂停、空、正在刷新或模态不允许时退出。此处后台队列模态校验通过。设置 flushing 后 99 确认作业活跃。此检查已取消且 alarm 已释放时 123 取出并拒绝待处理项，再传播取消。正常 243 在锁内逐桶展平 keySet 并清表，287 按 priority 升序稳定排序，312 进 executeUpdates。finally 复位 flushing，空时结束活动。主动 flush 的 doFlush 是另一条同步入口。
* executeUpdates$suspendImpl 每个索引在 117 检查活跃。此检查捕获取消时保留从当前索引开始的剩余段。alarm 已释放则逐个 211 拒绝，否则在锁里逐个 348 调 put 放回，锁外 474 拒绝被替换的对象，然后重抛取消。此处理对应检查活跃的异常边界，不能外推为任意插件异常均重排。
* 正常项前进索引，539 setProcessed，547 检查 isDisposed 或 isExpired，过期 555 拒绝，其余 599 调可挂起的 execute。这里 Update 两个状态的缺省检查均 false。ExternalToolPass$1.execute 调 run，正常和异常出口都 resume Java continuation。管理器释放时队列失活、释放 alarm 并取消待处理项。

## 拒绝产生什么结果

ExternalToolPass$1.setRejected 首先置 Update.rejected。11 若项目还在，以新的 DaemonProgressIndicator 进入 BackgroundTaskUtil.runUnderDisposeAwareIndicator。在 Cancellation.executeInNonCancelableSection 内执行阻塞读操作，直接 doFinish。没有重做收集、doAnnotate、doApply 或重新比较原修改戳。被替换的未执行项因 holder 尚未建立，可能发布空列表。finally 仍置 volatile externalUpdateTaskCompleted。

BackgroundTaskUtil 对 StandardProgressIndicator 包 SensitiveProgressWrapper，其余新建 EmptyProgressIndicator。以该指示器运行，向 parent 登记取消钩子，父组件已释放或登记失败抛 ProcessCanceledException。释放时若仍运行则取消，finally 释放登记对象。此处新建指示器与等待 getInfos 的调用方指示器分开。

Rust `76d1a4b` 的 `crates/engine/src/tools/code/inspection.rs` 入口预算、`crates/inspect/src/lib.rs` 的本次分析和返回值尚不能表示被同 PSI 文件后续任务替换或截止后发布的状态。需区分入队就返回、排队被拒绝、启动后文档变化、实际输出为空以及外层取消。静态次序没有给出实际线程调度或运行时间。
