# 第十轮框架入口和检查

沿用[六项目回放的固定构建](round10.md) IU-263.8311.190 和 Temurin 21.0.13.1。每组用单独的 IDE 配置，在索引就绪后对同一文件交替调用两次 `get_file_problems` 和两次 `lint_files`，后者的最低严重性为 warning，保留检查 ID 和重复次数。每组都对照原始响应和单项检查。

## JUnit 嵌套测试

PetClinic 的 PetControllerTests 和 PetValidatorTests 中，17 条多报落在三个带有 Nested 的内部类和其中的方法。用 [NestedHooks](../../tests/fixtures/inspections/entry_points/NestedHooks.java) 分别测试项目内声明的注解和实际的 JUnit Jupiter 6.1.3、Platform Commons 6.1.3、API Guardian 1.1.2、OpenTest4J 1.3.0。两组 IDEA 每次都报 8 条 unused，de25037 都报 17 条。另有 11 条其他检查，包含命名、注解保留期、内部类静态化和测试声明合法性，单独核算。

REA 复核 junit.jar（SHA-256 前缀 f8a26ef748d8）的 JUnitEntryPoint、JUnit5ImplicitUsageProvider 和 JUnit5ImplicitUsageProviderKt，以及 intellij.java.execution.impl.jar 的 JUnitUtil。分开处理以下判断。

* nestedClassIsImplicitlyUsed 对类执行包含元注解的 Nested 检查。即使内部类私有、没有合法测试方法，类也可能隐式使用。
* isJUnit5TestClass 在普通可运行类判断之前，单独接纳具有外部类、非私有、非静态且带 Nested 元注解的类。静态嵌套类走普通路径。
* isTestMethodOrConfig 仍校验方法。私有、静态的普通 Test 方法以及普通辅助方法没有获得豁免。组合注解可以标记测试类，同时仍触发独立的测试声明检查。

原实现先对所有内部类执行静态限制，从而跳过了上述第二条路径。对照保留普通内部类、私有内部类里的测试方法和未标记的辅助方法。

`junit_and_testng_apply_distinct_class_visibility_and_method_rules` 先在同样的 17 处位置失败。分离类的隐式使用和方法的测试入口后，8 处位置逐一匹配，原集中的 JUnit 4、JUnit 5、TestNG、模块和其他入口测试共 10 项通过。
