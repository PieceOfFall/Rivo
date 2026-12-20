# 八个共享 ResourceVisitor 的检查

IU-263.8311.190。[访问器分派](gadgets-visitors.md)中的八个短名均来自 JAVA 的 localInspection，EP 默认关闭、WARNING，未额外声明 requiredFeatures。上游的方案仍可启用其中任意项。`AutoCloseableResource` 单独走[另一访问器](auto-closeable.md)。

## 判定顺序

ResourceInspection.ResourceVisitor 对方法调用和 new 先调父访问方法。isNotSafelyClosedResource 在 5 问具体类 isResourceCreation，14 取绑定变量，19 排除 PsiResourceVariable，31 排除安全关闭，42 排除工厂关闭，54 排除[逃逸](resource-escape.md)，65 排除直接作为 AutoCloseable.close 限定符。全部通过才在各自访问方法的 32 处调用 registerMethodCallError 或 registerNewExpressionError，传创建表达式。消息键为 `resource.opened.not.closed.problem.descriptor`，传入该表达式类型的 presentableText，锚点见[公共登记器](gadgets-reporting.md)。

TypeUtils.expressionHasTypeOrSubtype 的单名称重载在 11 建单元素 String 数组，18 调可变参数重载。对 null 表达式或类型直接失败，FunctionalExpressionUtils 对函数式表达式取目标接口类型，其他取 getType。联合异常类型先取最小上界。数组路径返回第一个匹配的类型名，Iterable 路径返回布尔值。InheritanceUtil 对类类型先保证有效再 resolve，交类型任一分量满足即成功。以解析到的类的 resolveScope 查目标类型，缺失为 false，非严格模式接受 PSI 等价或深层继承。

## 创建条件

| 短名 | 按运行顺序核对的正条件 |
|---|---|
| ConnectionResource | 方法调用。MethodCallUtils.isCallToMethod 匹配 javax.microedition.io.Connector.open。 |
| RecordStoreResource | 同一路径匹配 javax.microedition.rms.RecordStore.openRecordStore。覆写 isResourceClose 在变量上查 closeRecordStore。 |
| HibernateResource | 调用名 openSession，必须有 org.hibernate.SessionFactory 或子型限定符，未附加返回类型判断。 |
| JNDIResource | list 或 listBindings 要求限定符为 javax.naming.Context 或子型。getAll 要求 javax.naming.directory.Attribute 或 Attributes 或子型。new 检查 javax.naming.InitialContext 或子型。 |
| SocketResource | accept 要求 ServerSocket 限定符和 Socket 结果。new 接受 java.net 下 Socket、DatagramSocket、ServerSocket 或子型。 |
| IOResource | 非 new 只接受 getResourceAsStream，限定符是 java.lang.Class 或 ClassLoader，结果为 java.io.InputStream 或子型。new 要求 java.io.Closeable 或子型，并排除配置的 ignoredTypes。两条路径的忽略条件不同。 |
| ChannelResource | getChannel，限定符必须匹配下述十项之一，返回值还要匹配 java.nio.channels.Channel。 |
| JDBCResource | 必须是调用且名称在候选集合。resolveMethod 失败即退出，成功再按下述表逐项比较方法名与声明类，接受非严格继承。 |

* 前两项先比方法名，再解析调用，对实际方法执行 MethodUtils.methodMatches，传入的返回类型和参数类型数组均为 null，因此不限制返回类型和形参数目，声明类仍做非严格继承检查。它们的 writeSettings 直接委托 XmlSerializer 和实例过滤器。
* IOResource 的 ignoredTypesString 缺省为 java.io 下 ByteArrayOutputStream、ByteArrayInputStream、StringBufferInputStream、CharArrayWriter、CharArrayReader、StringWriter、StringReader。构造时和读设置后均清列表再按逗号拆，写回前按当前顺序拼接。
* ChannelResource 检查 java.net 下 Socket、DatagramSocket、ServerSocket、SocketInputStream、SocketOutputStream，java.io 下 FileInputStream、FileOutputStream、RandomAccessFile，以及 com.sun.corba.se.pept.transport.EventHandler、sun.nio.ch.InheritedChannel。八项中只有它重写 isResourceFactoryClosed。限定符须是可解析到 PsiVariable 的引用，从创建处沿外层 try 逐个查该工厂变量的 finally 关闭，遇 PsiMember 停。任一个命中即可。
* JDBCResource 的两列依次为 java.sql.Driver.connect、java.sql.DriverManager.getConnection、javax.sql.DataSource.getConnection、java.sql.Connection 上的 createStatement、prepareStatement、prepareCall，以及 java.sql.Statement 上的 executeQuery、getResultSet、getGeneratedKeys。相同方法名的多个声明类都能比较，不以第一次名字相等但类型不匹配为终止条件。

`crates/inspect/src/exceptions` 已有自动关闭资源关联的异常逻辑。它处理关闭时的异常，不能据此认定已经具备这些资源泄漏检查。在当前 Rust 树未查到以上短名的对应实现。
