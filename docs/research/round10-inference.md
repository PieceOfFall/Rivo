# Java 快速文档的声明契约与委托

沿用[六项目](round10-six.md)的 IU-263.8311.190 和 Temurin 21。新增 Java 17 项目共 75 个 get_symbol_info 请求，包含同一源码更改包名、同名重载、静态与实例方法、返回不同种类对象和不同的前置语句。IDEA 用完成索引后的 direct MCP，Rivo 用严格 stdio。116a094 在这组请求上为 38/75。先取同一版本安装包中 intellij.java.analysis.impl.jar（fd11dec28f82），用 REA 与 Fernflower 检查下列分歧。测试样本见[方法声明](../../tests/fixtures/navigation/returns/guards/)。

## 声明的优先级和范围

DefaultInferredAnnotationProvider.findInferredAnnotation 先问 getHardcodedContractAnnotation，再处理一般的推断与抑制。HardcodedContracts.getHardcodedContracts 通过 CallMapper 检查静态方法的声明，getHardcodedMutation 提供配套的纯度。重点是解析到的声明和形参，方法体相同不意味着契约相同。

* Guava Preconditions 的静态 checkState 和 checkArgument 至少一个参数时，首参 false 即失败。静态 checkNotNull 首参为 null 时失败，后续默认分支返回第一个参数。该匹配条件没有限制参数类型。无参和实例方法没有命中。对照中的方法体即使写静态字段，命中规则后仍有 pure 属性。其他包同名声明遵循一般推断。
* Commons Lang 两代 Validate 和 Spring Assert 的 isTrue、state 与 notNull 走另一条路径，没有静态要求。notNull 返回 void 时不产生返回参数的分支。
* StandardMethodContract.toNonIntersectingStandardContracts 在委托调用前把有序规则改写为不相交的条件。直接看方法时的默认分支仍为通配符。映射 returnParameter 和 returnThis 时，DelegationContract 读取调用处对应的实参和限定表达式。没有写出接收者时，不能把被调方法的 this 直接带到调用方。单独一条调用语句也能进入委托推断。

MethodReturnInferenceVisitor.isDereferencedInside 只把局部引用用于限定另一个引用或访问数组视作直接解引用。先将一个参数传给 Objects.requireNonNull，再返回原参数，和直接返回调用结果属于两条不同路径。两个独立样例中，前者的快速文档没有方法级 NotNull。原有 Rust 返回值推断额外按调用文本识别 requireNonNull，会错误覆盖这一步。
