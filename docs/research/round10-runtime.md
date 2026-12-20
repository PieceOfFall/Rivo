# 第十轮 JPS 运行时类冲突

[六项目主录制](round10-six.md)中若依的 87 条 ClassOverriddenAtRuntime 分为 71 条类引用和 16 条成员引用。对照实验只把模块级库改为共享项目库，保持六模块、134 个归档、顺序和源码不变。IDEA 对这项检查不再报告。主录制保留模块级库。

## 独立复现

仍用 IU-263.8311.190、Temurin 21.0.13.1、Java 17 和索引完成后的 direct MCP。构造两个 13 模块项目。每个项目 10 个消费模块，每个消费文件用 get_file_problems 和 lint_files 各一次。base 模块有未导出的 api 库，published 导出同一库，relay 依赖 base。copy 是 api 的逐字节副本。以下每个数字是单次 lint_files 的本检查条数。

| 消费者的声明顺序与源码集 | 模块库 | 共享项目库 | 报告的入口 |
|---|---:|---:|---|
| base 后接 api | 17 | 0 | base |
| api 后接 base | 0 | 0 | |
| relay 后接 api | 17 | 0 | relay |
| published 后接 api | 0 | 0 | |
| base 后接 copy | 17 | 17 | base |
| PROVIDED base 后接 api | 17 | 0 | base |
| TEST base 后接 api，生产 | 0 | 0 | |
| TEST base 后接 api，测试 | 17 | 0 | base |
| RUNTIME copy 后接 api | 17 | 17 | copy |
| PROVIDED api 后接 copy | 0 | 0 | |

[公开测试](../../crates/engine/tests/analysis/dependency_checks/runtime.rs)保留注解、静态导入、类型、构造、全限定引用、嵌套类、显式与隐式接收者，以及连续调用和字段读写。修复前第一个阳性组返回 0 条。每个阳性文件有 11 个类引用和 6 个成员引用。初次造样时模块的库路径未能在 IDE 中解析，已改为相对模块的路径并纠正包目录，只核算可解析的复测。

## 实现依据

* ClassOverriddenAtRuntimeInspection（intellij.java.analysis.impl.jar，SHA-256 前缀 fd11dec28f82）按文件所属模块、是否测试代码、类全名查两个作用域。外部构建系统管理的模块跳过。只在编译和执行都能找到类且两者不相等、双方能归到直接依赖时报告。普通导入跳过，顶层类引用报在整个引用的起点，实例成员报在成员标识符，静态类限定和无接收者的引用不再重复报成员。
* ModuleWithDependenciesScope.RootCalculator、ModuleScopeUtil.getOrderEnumeratorForOptions（intellij.platform.analysis.impl.jar，7cbd299b605c）与 OrderEnumeratorBase.doProcessEntries（intellij.platform.projectModel.impl.jar，40f481e4bb87）按声明顺序深度优先处理模块和库，对模块去环。编译路径递归后只跟随导出的传递依赖。ModuleRuntimeScope 不设置 runtimeOnly，生产范围保留 PROVIDED。TEST 依赖按是否测试源码选择。
* 在支持共享源码的分支，根集合保留上下文。LibraryContextImpl（intellij.platform.projectModel.impl.jar）以 LibraryId 决定相等性。同一物理路径上的独立模块库可以不同。共享项目库则共用身份。原模型分开保存模块和库，不能还原交错次序，归档又按路径去重，丢失了第二个判断需要的库身份。

首版运行时引用检查在 same 组找齐 17 项，同时对 Value.Inner 的两处引用额外报告 Inner。反编译检查的 checkExplicitClassReference 用 getContainingClass 排除这种情况。原来的类文件视图用全限定名的最后一个点确定包，无法还原这条关系。保留 JVM InnerClasses 与 EnclosingMethod 的事实后，20 个公开对照均通过，包含所有阳性组的位置、重复次数、消息和所有阴性组的零条数。静态导入只对类型限定符报告。类目录仍按物理路径和文件戳复用，模块级和共享库的身份由各自模型中的定义持有。

## 原清单复测

15bb16a 的 release 在两个独立项目上逐条比较 lint_files 的完整诊断（包括位置和重复数），模块级库 102/102，共享项目库 34/34。若依原项目 87/87，共享库对照 0/0，四组均无该项多报。其他检查仍有差异。六项目 get_file_problems 新增 87 条正确诊断和两份完全相同的响应，未丢失已匹配项。若依新结果中还有 7 条多报和 41 条漏报。

目前验证的范围为二进制库之间的冲突。源码类与二进制或其他模块源码类发生遮蔽、由外部模型提供的模块属性，以及尚未覆盖的依赖种类需要独立复测。
