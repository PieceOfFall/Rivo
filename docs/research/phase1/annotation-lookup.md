# 声明、类型与继承注解

IU-263.8311.190。[方法契约](method-contracts.md)的 `JavaMethodContractUtil.findContractAnnotation` 默认把 `skipExternal` 置为假，沿 `AnnotationUtil.findAnnotationInHierarchy` 取注解。以下对照同版 class 的反编译结果和方法内字节码偏移。不同 API 对同一声明可取到不同的子集。

## 一次取一个

* `findAnnotationAndOwnerInHierarchy` 在 21 查自己，命中直接返回注解和对应声明。40 取有序父声明表，76 对每个父声明作单层查找，到第一个命中停止。父级的源码注解不会抢在子级的外部或推断注解前面。
* `findAnnotation` 处理空声明和空可变参数名列表。集合重载调用 `findAllAnnotations`，列表空给 null，否则取第 0 项。后者在 19 收自身，只有允许非代码来源时才在 33 取其余，66、81 依次追加。即使自身命中，这条合并路径仍可能计算非代码部分。`skipExternal` 会同时屏蔽外部与推断来源。
* `findOwnAnnotations` 没有修饰列表则无自身结果。按列表中注解的次序遍历，任一请求名满足 `hasQualifiedName` 且 85 通过 `isApplicableToDeclaration` 才保留。没有可推定的位置目标就放行。否则从位置目标中去掉 `TYPE_USE` 再查 `findAnnotationTarget`，只拒绝 null，`UNKNOWN` 通过。
* `findNonCodeAnnotations` 对局部变量直接返回 null。其余在 28 经 `AnnotationCacheOwnerNormalizer.normalize` 规范化，项目没有该服务保留原对象。`intellij.platform.uast.ide.xml` 注册的 `UastAnnotationCacheOwnerNormalizer.doNormalize` 在 7 检查 UElement，25 取 Java PSI，39 确认实现 `PsiModifierListOwner` 才替换。50 经 `NON_CODE_ANNOTATIONS_KEY` 取得该对象的参数化缓存，内部 `ConcurrentFactoryMap` 以传入的名字集合为键，依赖 `PsiModificationTracker.MODIFICATION_COUNT`。不能先按名排序或按短名归并。
* `AnnotationUtil.lambda$static$1` 检查声明有效性。19 先向外部服务查询这批名称，68 按集合遍历顺序逐名向推断服务查询。已有外部结果也保留后续推断项。这里调用推断服务的单名重载。

## 父声明顺序

`getSuperAnnotationOwners` 也先规范化，在声明上缓存 `LinkedHashSet` 顺序转成的列表，依赖 PSI 修改计数。空表返回共享空列表。

1. 方法跳过 static。从[层级签名](method-hierarchy.md)取得直接上层签名，`collectSuperMethods` 在 81 以最初的查询位置和空访问对象类重新判[可访问性](member-access.md)，95 首次加入后才在 111 递归。遇到不可访问方法就不沿该边上溯。
2. 类走 `InheritanceUtil.processSupers(class, false, …)`，排除自身并记录已访问类。每层先按接口顺序处理并下钻各接口，再处理父类。
3. 形参要求父节点是参数表。`collectSuperParameters` 取参数序号，遍历父方法时只有序号小于其参数个数才加入对应形参。lambda 先从目标接口找[函数方法](lambda-interface.md)，处理其同位置形参，再处理它的父方法。普通方法从父方法开始。

## 位置与目标

`AnnotationTargetUtil.getTargetsForLocation` 产生有序数组。类的修饰列表必须是该类自己的。无合适位置或无类型元素的 lambda 参数给空数组。

| 位置 | 依次考虑 |
|---|---|
| 包、模块 | 各自只有 PACKAGE 或 MODULE |
| 类型、类型形参 | TYPE 或 TYPE_PARAMETER，再 TYPE_USE |
| 注解类型 | ANNOTATION_TYPE、TYPE、TYPE_USE |
| 构造器、普通方法、字段、形参 | 各自的 CONSTRUCTOR、METHOD、FIELD、PARAMETER，再 TYPE_USE |
| 局部、增强 for 变量、模式变量 | LOCAL_VARIABLE、TYPE_USE |
| record 分量 | RECORD_COMPONENT、FIELD、METHOD、PARAMETER、TYPE_USE |
| 接收形参、类型和类型元素 | TYPE_USE |

`getAnnotationTargets` 要求注解类型和修饰列表，将计算结果缓存在列表上，依赖 PSI 修改计数。`calcAnnotationTargets` 缺 `java.lang.annotation.Target` 时给 PACKAGE、TYPE、ANNOTATION_TYPE、FIELD、METHOD、CONSTRUCTOR、PARAMETER、LOCAL_VARIABLE、MODULE、RECORD_COMPONENT。没有 TYPE_USE 或 TYPE_PARAMETER。存在 Target 时取显式默认属性的 detached 值。`translateTargetRef` 在 20、31 对 Java 引用先用名字查枚举，37 解析引用，若得到枚举常量，61 再试其名。单个引用翻译失败返回 null。数组只收能翻译的项，即使空集也保留。

`findAnnotationTarget` 对空候选、未解析注解或未知目标给 UNKNOWN。有目标集合时依候选顺序取第一个非 UNKNOWN 且集合包含的值，全部不符才给 null。`isTypeAnnotation` 要求结果等于 TYPE_USE。`isStrictlyTypeUseAnnotation` 对直接挂在 Java 代码引用或类型元素下的注解返回真。其余需包含 TYPE_USE，且仅有该目标、属于空性注解或没有匹配的非类型目标三者至少一项成立。`getTarget` 对非编译声明优先用可标注的方法返回类型或变量类型，其他情况取修饰列表。

## 其他调用方不能混用的接口

* `findAnnotations` 只遍历自身修饰列表，用非空 `getQualifiedName` 和集合 contains 过滤，不判上述声明位置。`getAllAnnotations` 拼接列表、外部与可选推断注解，按参数选择是否再归入上层。类走 `getSupers`，方法和方法参数按直接父签名递归，先放入 visited 再以本层 owner 判可访问性，参数还按序号取对应位置。
* `isAnnotated` 缺修饰列表给假，先查声明。位 8 也查方法返回或变量类型，lambda 参数要求有类型元素。位 2 先查外部声明，若还开 8 再查空类型路径。位 4 查推断。位 1 沿方法 `findSuperMethods` 或类 `getSupers` 递归，有 HashSet 防环。任一步命中即可结束。
* `getStringAttributeValue`、`getBooleanAttributeValue`、`getLongAttributeValue` 先 `findAttributeValue`，用 Java PSI 常量求值，分别要求 String、Boolean 或 Number 后取 long，类型不符给 null。`getDeclaredStringAttributeValue` 仅查显式属性。

Rivo 对照 `crates/java/src/annotations.rs` 的 `short`、`imported`、`known`、`arguments`、`entries`、`literal`、`strings`、`first`、`named`，`annotations/nullability.rs` 的 `null_default`，及 `crates/classpath/src/classfile/annotations/contracts.rs`。核对要保留声明与类型路径、名字集合、注解来源和父声明位置。仅识别注解名及字面量还无法推出选择结果。外部数据文件、推断提供器、常量折叠、空性配置和缓存失效的上游分别继续追踪。
