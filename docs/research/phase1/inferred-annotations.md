# 推断注解的来源和顺序

IU-263.8311.190。[按名取注解](annotation-lookup.md)与获取所有注解调用的重载不同。`intellij.java.analysis.impl.analyzer.xml` 注册项目服务 `InferredAnnotationsManagerImpl`。`JavaPlugin.xml` 中 `lang.inferredAnnotationProvider` 有 Default 与 Protobuf 两项，`intellij.lombok.xml` 有 Lombok。分离前端还声明了 Dummy 服务。以下按分析侧实现追踪，扩展的实际安装与启用依项目而定。

`InferredAnnotationsManagerImpl.findInferredAnnotation` 按项目扩展列表次序向每项请求单名，首个非空即 `markInferred` 并返回。`findInferredAnnotations` 遍历每个提供器的列表，逐个标记再追加，不消重。标记写入注解对象的 `INFERRED_ANNOTATION` 用户数据，值为 Boolean.TRUE。

## 默认提供器的单名路径

`DefaultInferredAnnotationProvider.findInferredAnnotation` 的字节位置如下。

1. 20、30 仅放行 JetBrains 的 Contract、Unmodifiable、UnmodifiableView，及项目当前默认的 Nullable、NotNull 两个全名。实验集合为空。39 用 `PsiUtil.preferCompiledElement`，实际取 `getOriginalElement` 并检查是否为修饰列表所有者，否则保留原输入。
2. 65 对方法的 JetBrains Contract 先求内置注解。类全名以 `org.assertj.core.api.` 开头且不等于 `org.assertj.core.api.AbstractThrowableAssert` 时直接合成纯方法。其他向 [HardcodedContracts](builtin-contracts.md) 传方法和空调用现场，得到非空列表才连同内置副作用生成注解。成功立即返回。
3. 78 调 `ignoreInference`。可覆写方法只有 `PsiMethodImpl` 且 `JavaSourceInference.canInferFromSource` 通过才继续。请求 Contract 且已有内置契约则退出。请求两种默认空性且 `PsiUtil.getTypeByPsiElement` 所得类型的 TypeNullability 已知则退出。默认非空的参数在有父节点时还要排除内置契约。`PsiUtil.canBeOverridden` 必须有包含类、非构造方法、无 static、final、private，且类非匿名、非 final。
4. 87 只给 `PsiCompiledElement` 开字节码路径。字段允许，方法要求不可覆写，参数要求声明在不可覆写的方法中，其余拒绝。102 调 `ProjectBytecodeAnalysis.findInferredAnnotation`，非空立即返回。
5. 114 起分源码后备。默认空性在 178、194 对源码方法或参数推断，208 要求返回的注解全名符合请求。两种不可修改性在 244 进入同一函数，没有对应的二次全名过滤。270 的契约后备只处理源码方法。

源码方法的返回类型必须存在且非基本类型，`findExplicitNullability` 无结果才推断空性。仅把确定的两种结果交给字节码服务创建对应注解。参数也排除显式空性且要求父节点为参数列表。若声明是 `java.util` 中 List、Set、Map 或 EnumSet 的 `of`，直接取非空。其他参数推断仅接受 NOT_NULL。源码方法已有显式 JetBrains Contract 时不合成契约。方法修饰列表或返回类型已有两种不可修改性之一时不合成不可修改性，否则用 `inferMutability(...).asAnnotation`。

生成契约只留下 `StandardMethodContract`，用分号和一个空格连接。纯方法不写变更串，非纯且变更签名不是未知值时才写其字符串。`JavaMethodContractUtil.createAttributesText` 在有序表中先放非空 value，再放 pure 或非空白 mutates。只有 value 时省去属性名。属性全空则没有注解。其余交 `ProjectBytecodeAnalysis.createContractAnnotation`。

## 复数路径

`DefaultInferredAnnotationProvider.findInferredAnnotations` 在 9 转原始声明，22、36 先收字节码结果。每项 74 过上述忽略逻辑，88 再过 `ignoreByteCodeAnnotation`，后者排除默认空性与声明上任何空性注解共存的情形。121、127 再加内置契约。源码方法仅在没有内置且允许时加源码契约。两种默认空性只要有一种允许，就在 199 求值，并在 218 再用实际结果名过滤。参数只检查默认非空。270 最后尝试不可修改性，无单名入口那次统一的 `ignoreInference`。因此枚举全部后按全名筛选，不能复现所有单名调用。

## 其他提供器

* `ProtobufInferredAnnotationProvider.isProtobufGetter` 要求 PsiMethod、名字以 get 开头、非 static、有包含类、返回类型不属于基本类型。直接遍历该类 extends 列表的引用类型。`TypeUtils.typeEquals` 使用非空类型的 `equalsToText` 比较 `com.google.protobuf` 下 GeneratedMessage、GeneratedMessageV3、GeneratedMessageLite。没有无参检查，也没有遍历完整继承树。默认工程无结果，单名只接受项目默认非空名，批量给单项非空列表。
* `LombokInferredAnnotationProvider` 只对 `LombokLightMethodBuilder` 读取键 `lombok.contract` 上的 JetBrains Contract，批量复用单名结果，缺值为空。`LombokLightMethodBuilder.withPureContract` 和 `withMutatesThisContract` 分别用空宿主创建 `pure=true` 与 `mutates="this"` 的注解，在 project 上缓存，依赖 NEVER_CHANGED，再把对象写入方法。核对 `intellij.lombok.jar` 对两个方法的引用及实际调用指令，`GetterFieldProcessor.createGetterMethod` 88、`WitherFieldProcessor.createWitherMethod` 90、`WithByFieldProcessor.createWithByMethod` 107 写纯方法，`SetterFieldProcessor.createSetterMethod` 126 写修改接收者。Wither 与 WithBy 构造后还会设置 write access，这个属性与契约是两份数据。[处理器入口](generated-members.md)另列。

Rivo 对照 `crates/java/src/navigation/java_doc/expressions.rs` 的 `infer_contracts`、`post_process_contracts`，`expressions/mutability.rs` 的 `declared_mutability`、`delegate_mutability`，`crates/classpath/src/sdk_docs/contracts.rs` 的 `contract`、`parameter_contract`，以及 `crates/java/src/lombok/mod.rs` 与 `resolve/lombok.rs`。文档和检查各自拿到的声明身份、请求方式及注解顺序需要分开核实。下一层是源码轻树推断、字节码方程、外部注解以及项目的空性名称配置。
