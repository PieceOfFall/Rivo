# 从轻树到源码推断索引

IU-263.8311.190。`ContractInferenceGist` 创建 `contractInference` 版本 14 的 PsiFileGist，以 `MethodDataExternalizer` 保存整数到 MethodData 的稀疏映射。计算函数取 `file.getNode().getLighterAST()`，`ContractInferenceIndexKt.indexFile` 从根访问，结果供[源码推断](source-inference.md)读取。

## 两侧如何对应同一方法

* `InferenceVisitor.visitNode` 遇 CLASS、ANONYMOUS_CLASS 先计算类信息。METHOD 节点调用 `calcData`，有结果才在 95 写当前方法序号，无论是否有数据都会使序号加一。120 用 `JavaLightStubBuilder.isCodeBlockWithoutStubs` 剪枝，细节见[源码存根](source-stubs.md)。ANNOTATION_METHOD 不在 METHOD 计数里。
* `getIndexedData` 先在文件上取得缓存映射，再按方法对象查。`getIndexedData$lambda$0` 在 12 取文件数据，21 调 `bindMethods`，34 建缓存依赖，数组唯一元素是文件。`bindMethods` 在 22 取 `getStubbedSpine`，按存根次序逐个看 56 的类型。只对 METHOD 用当前方法序号查稀疏表，非空才在 99 取该存根的 PSI 作键，131 递增方法序号，134 递增存根下标。跳过没有记录的方法时也要保持两侧序号一致。

## 类和方法的第一轮判断

`calcClassData` 匿名类起始有父类且 final。父节点为声明语句则先设子类范围仅限本地。顺序看子节点，修饰列表以 final 标志更新 final，必要时看 private。record 或 enum 关键字置 final，含常量初始化类的枚举常量可清掉 final。extends 列表有代码引用置有父类。记录每个有名字段到其修饰列表的映射，收集非静态字段初始表达式及实例初始化块。用同一个构造模式的纯度访问器依次访问，任一步无结果、有单次调用或变更引用非空就判初始化不纯并停止。

`getInferenceMode` 在轻树阶段对 final 或仅本地子类的类、没有 TYPE 子节点的构造器、带 static、final 或 private 的方法启用完整推断，其他方法只推断参数。稍后 PSI 还要判断匿名类使用和子类，不从此处直接判定可展示性。

`calcData` 的次序如下。

1. 11 找 CODE_BLOCK，缺失退出。27 取参数名，60 判模式。仅参数且无参数名退出。89 取语句，108 推断非空形参位图，仅参数在 130 直接构造数据。
2. 取类字段表或空表。161 检查构造器。构造器若缺类信息、有父类或实例初始化不纯，则停用纯度分析。226 对语句推断预契约。再建返回值与纯度访问器。
3. 341 对每个语句遍历，跳过 CLASS、FIELD、METHOD、ANNOTATION_METHOD、LAMBDA_EXPRESSION 子树。`calcData$lambda$0` 总是先访问返回值，再在允许时访问纯度。纯度访问器返回假只会停止此后的纯度分析，该回调仍返回真。独立用于类初始化时 `walkMethodBody` 的处理器返回假则直接 stopWalking。
4. 353、367 分别取返回值和允许的纯度结果。372 经 `createData` 构造记录，若返回、纯度都空且契约与位图都空则不存。否则附带方法体起止偏移。

## 存储格式与还原

`MethodDataExternalizer` 以序列保存每对方法序号及数据。单项按下列顺序写读。

| 项目 | 编码 |
|---|---|
| 可缺返回结果 | 标志 0 加空性序号，或 1 加空性序号与委托范围序列。读端非零走后者 |
| 可缺纯度结果 | 是否修改接收者、变更引用范围序列、可缺单次调用范围 |
| 预契约序列 | 0 委托表达式范围及取反位，1 已知契约的约束序列与返回序号，2 调用范围与状态序列，3 嵌套取反，4 待查副作用的范围与嵌套契约序列 |
| 参数位图 | BitSet 字节数组，断言长度小于 256，单字节长度，读端按无符号长度 readFully |
| 方法体 | `writeINT` 编码起止偏移。表达式范围同样两整数，但以块起点为基准 |

写未知预契约会抛异常。`readContract` 在 6 的 tableswitch 只列 0 到 3，缺省分支读副作用过滤器。约束按枚举字节下标取，返回值走 `ContractReturnValue.valueOf`。

`MethodData.methodBody$lambda$0` 在 1 查 stub。存在时复用已保存的分离块，否则从文档取最后已提交文本，截取方法体并以方法为上下文创建代码块。无文档改取方法体。断言检查块的父节点或所属文件上下文。没有 stub 就在 96 直接取方法体，缺失抛 `CannotRestoreExpressionException`。`ExpressionRange.restoreExpression` 加回实际块起点，用 `PsiTreeUtil.findElementOfClassAtRange` 取表达式，没有也抛该异常。

`handleInconsistency` 保留取消异常。52 先读旧 gist，76 使虚拟文件数据失效，96 用当前轻树重建。映射不同则 125 再失效，并带两份映射报 Gist outdated。相同则 193 校验 stub 文本，199 重新绑定，当前方法的数据不同报 Cache outdated 并附实际与缓存项。都相同就返回原异常供调用方抛出。

Rivo 对照 `crates/java/src/navigation/java_doc/expressions.rs` 的 `declaration_tree`、`infer_symbol`、`infer_source`。前者按需解析并在当前对象保留语法树，后者还有活动符号数量达到 8 或重复进入时退回声明信息的路径。这里应分别核对文件修订、方法身份、方法体偏移、递归条件和未知结果的来源。IDEA 的文件级 gist 存取、预契约解释和具体访问器继续分开追查。
