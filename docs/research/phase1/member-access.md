# 成员可访问性和候选有效性

IU-263.8311.190。与[引用解析](reference-resolution.md)、[父方法查询](super-search.md)及[模块访问](java-module-access.md)相接。以下数字为方法内 JVM 偏移。

## 候选保存了什么

`CandidateInfo` 的 accessProblem 构造入口存它的反值。传 place 的入口将可访问位留空。换 substitutor 的复制入口保留原来的可访问缓存、静态问题、当前文件上下文和 place，但清掉 accessClass 与包前缀标志。`isAccessible` 在 6 命中缓存直接返回，否则先假定 true。无位置时沿用这一值。有位置时 75 查询成员，169 查询包，180 存回。`equals` 会触发此计算，还比较实际类、标志、accessClass、候选、文件上下文、place 和替换器。

当 75 成功且成员是 private、位置是引用表达式、122 判断 SDK 至少 1.7 时，129 还排除经方法调用结果的通配访问。限定表达式必须是方法调用，24 解析方法，48 取声明返回类型，63 用该结果替换，72、80 是捕获或普通通配就拒绝。`JavaVersionServiceImpl.isAtLeast` 转给 `JavaSdkVersionUtil`，按 PSI 所属模块找 SDK，必要时转依赖的 JavaSdk 类型。版本缺失时 22 跳到 true。这里用 SDK 判断，与源文件语言级别分开。

`CandidateInfo.isValidResult` 还要求没有静态上下文问题。`MethodCandidateInfo` 再要求适用。`ClassResolverProcessor` 计算支配关系时对 private 类另查外层上下文中是否有与声明容器同一对象的类。`VariableResolverProcessor.stopAtFoundResult` 在父判断可停且 Java 片段装了 visibility checker 时，针对成员用 placeFile=null 再跑底层访问判断，决定是否真的停止。

## helper 外层和上下文

`PsiUtil.isAccessible` 走项目的 JavaPsiFacade resolve helper。`PsiResolveHelperImpl` 在 35 查 `JavaResolveUtil`。通过且成员是非形参的类才在 67 查模块图，包入口直接按限定名和空文件查图。74 若成员位于隐式类、使用点却没有等价的隐式类，最终仍拒绝。层级签名加入父边与候选有效性都会使用这一层。

`JavaResolveUtil.isAccessible` 六参入口对目录位置、修饰列表存在、无接收类且访问等级为 2 的情形单独处理。`JavaDirectoryServiceImpl` 以原始虚拟目录查 PackageIndex，再按名字查包，只有取得包且成员在该包才接受。其余传入 place 的文件，七参入口按以下顺序判断。

1. 修饰列表缺失或 `isInJavaDoc` 则在 28 接受。从 place 沿 getContext 先遇到 PsiDocComment 才算注释，先遇到成员、方法调用或文件则停止。手动从注释所属声明调用 helper 时位置可能已不在注释中。
2. JavaCodeFragment 在 62 询问 visibility checker，VISIBLE 在 78 返回 true，NOT_VISIBLE 在 88 返回 false，缺失或 DEFAULT_VISIBILITY 继续。`PsiCodeFragmentImpl` 保存调用方设置的 checker。内置 EVERYTHING_VISIBLE 总接受，PROJECT_SCOPE_VISIBLE 依 `isInProject` 决定。非片段文件在 94 先试 FileResolveScopeProvider 的忽略访问标志，服务页面除外。
3. 有接收类时 132 先递归判断该类本身，接收类参数和 fileResolveScope 在内层清空。失败在 139 拒绝。随后用 `FileContextUtil.getContextFile` 沿 containingFile 的 context 递归还原宿主。双方都是服务页面则 177 放行。`PsiImplUtil` 经模板语言基文件是否为 ServerPageFile 判断。
4. 179 读 `PsiUtil.getAccessLevel`，依次 private=1、packageLocal=2、protected=3、剩余=4。宿主文件允许忽略访问或等级为 4，在 199 放行。此时接收类的递归判断已完成。

## 其余三种等级

**protected**。236 先比较所在包，同包即接受，异包但缺声明类则拒绝。成员本身是类时用 `getContextClass`，该函数沿 getContext 找到前一层为成员或文档注释的类。其他成员从最近上下文类开始，281 排除类本身修饰列表里的注解参数位置。在匿名类构造实参里则移至外层类。342 调 `canAccessProtectedMember`，逐层要求上下文类继承或就是声明类，且满足以下至少一项。成员是类、成员是 static、无接收类、接收类继承或就是当前上下文类。否则 58 继续向外，耗尽失败。

**private**。没有声明类时 357 放行。有接收类时先把声明类和接收类分别以对方为限制找顶层，385 要求 PSI 等价。405 若接收方是继承了声明类的匿名类且 place 本身不是匿名类，421 拒绝。`getTopLevelClass` 从传入位置开始沿上下文，排除匿名类。遇到形参才惰性判断 SDK 至少 1.7，低版本忽略形参。有对方限制时遇到继承对方的类可提前返回，否则取最外层有效类。

* 无 fileResolveScope 时 447 要求位置与声明的顶层类等价，456 排除位置在该顶层类自身注解参数里的情形。
* 有 fileResolveScope 时 482 要求该范围与声明顶层类等价，范围本身须为类，503 要求它不继承声明类。

**packageLocal**。529 先比包。缺声明类或位置类、任一为接口时同包即过。其余优先取接收类，否则取位置类的直接父类。603 仅当起点实际继承声明类时，逐个 getSuperClass 走到等价的声明类。中途缺类或 636 发现包不同则 643 拒绝。即使两端包相同也要检查中间继承链。

`JavaPsiFacadeImpl.arePackagesTheSame` 先还原上下文文件。文件相等或都为 JavaDummyHolder 直接为真。普通文件要求都是 PsiClassOwner 并比包名。仅一个 JavaDummyHolder 时由其 `isSamePackage` 处理，有上下文则回到上下文，没上下文且另一侧是 Java 文件则按空包判断。`isInPackage` 对普通文件要求 PsiJavaFile，并比较包的限定名。

## Rust 对照

`crates/java/src/resolve/doc_links.rs::doc_accessible` 对文档另算声明所有者与二进制包名。`types/inherited.rs` 和 `usages.rs` 中有同包、private、protected 等筛选。需分别核对具体使用点、当前文件解析范围、接收类、访问级别、模块和跨包路径，避免把单处文档可见性当成所有查询的公共判断。此处只确认代码分支。
