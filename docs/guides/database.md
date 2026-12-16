# 使用数据库

Rivo 支持 PostgreSQL、MySQL、Oracle、MongoDB 和 Redis。数据库连接需要受信工程。普通索引和代码工具不会连接数据库。驱动按需在 Rust 中创建短连接，无需 JDBC 或安装数据库客户端。地址格式遵循 IDEA。对 JDK 8 工程也适用。

## 连接设置

先检查 list_database_connections。它会加载工程的 .idea/dataSources.xml 中可识别的数据源以及 Rivo 保存的连接。Rivo 不执行工程中的驱动类或连接脚本。第一次编辑的配置写入当前用户的项目缓存，不回写工程。默认只读。使用专用的最小权限账户，在数据库侧限制读写和资源配额。

```sh
rivo --root /path/to/project --profile development call list_database_connections
rivo --root /path/to/project --profile development call create_database_connection \
  '{"name":"local","dbms":"PostgreSQL","url":"jdbc:postgresql://127.0.0.1:5432/demo","needToCheckDs":false}'
```

创建和编辑结果的 connectionInfo 包含生成的连接 ID。编辑时使用 connectionId，不提供 name。needToCheckDs 为 false 只检查参数，返回 UNSURE。test_database_connection 使用 id，尝试真实认证和版本查询。

| dbms | 示例地址 |
|---|---|
| PostgreSQL | `jdbc:postgresql://db.example:5432/demo?sslmode=verify-full` |
| MySQL | `jdbc:mysql://db.example:3306/demo?sslMode=VERIFY_IDENTITY` |
| Oracle | `jdbc:oracle:thin:@//db.example:1521/SERVICE` 或 `jdbc:oracle:thin:@db.example:1521:SID` |
| MongoDB | `mongodb://db.example:27017/demo?authSource=admin&tls=true` |
| Redis | `rediss://db.example:6379/0` |

只支持显式主机和端口。请按真实配置填写。默认普通连接不加密，远程传输应显式启用 TLS 并检查服务端证书。暂不支持代理、任意 JDBC 参数、SSH 隧道、钱包和多节点发现。Oracle 使用官方 Rust thin 驱动的预发布版，当前仅支持 TCP。在 Oracle AI Database 26ai Free 23.26.4.0.0 的本地服务名连接上做过验证。SID 形式只验证了地址解析。

## 凭据

在工程目录之外创建 JSON 文件。Unix 权限设为 0600。通过启动服务的环境变量 RIVO_DATABASE_CREDENTIALS 指向其绝对路径。每条记录仅在工程绝对路径、连接 ID、公开地址三者完全相符时生效。编辑连接后要重新检查这三个字段。

```json
[
  {
    "projectPath": "/path/to/project",
    "connectionId": "replace-with-created-id",
    "jdbcUrl": "jdbc:postgresql://127.0.0.1:5432/demo",
    "user": "demo_reader",
    "password": "replace-locally"
  }
]
```

MCP 会话创建或编辑连接时也可接收带 user 和 password 的 URL。凭据不写入连接目录，进程结束后失效。请避免用这种方式在对话、CLI 参数、终端历史或日志里传递口令。IDEA 的密码保险库不由 Rivo 读取。

与构建工具和终端共用服务时，子进程也拥有启动用户的文件访问权。仅在可信工程使用数据库凭据。对隔离要求较高的任务请使用单独系统账户和限定工具列表。

## 查询和取消

从 list_database_connections 取得连接 ID。同一个 MCP 进程保留查询历史与分页结果。execute_sql_query 要求提供 databaseName 与 schemaName，使用默认值可传空字符串。SQL 支持单条查询或受限的 DML、DDL。Redis 接受一条命令或 JSON 字符串数组。MongoDB 接受 JSON 命令文档，例如 `{"find":"people","filter":{"active":true}}`。不执行 Shell、Lua 或 MongoDB JavaScript。

```json
{
  "connectionId": "replace-with-created-id",
  "databaseName": "demo",
  "schemaName": "public",
  "queryText": "select id, name from people order by id"
}
```

text 为 CSV。出现 errorMessage 时不要自动重试写入。若 hasNext 为 true，用同一项目和 resultSetId，传入 offset 等于 nextOffset 的 fetch_query_result 继续读取。默认每页 500 行。严格模式的 `pageSize` 范围为 1 至 1,000，增强模式上限为 10,000。两种模式每页都限制在 2 MiB。每份结果限 100,000 行和 16 MiB，包括单元格开销。更大查询请缩小列、增加过滤或在服务端分段。每个工程缓存最多 24 份结果，总计 48 MiB，15 分钟过期。独立 CLI 调用之间不共享结果和会话。

list_recent_sql_queries 在同一工程内列出最近的查询和运行状态。cancel_sql_query 使用其中的 sessionId。PostgreSQL 与 MySQL 驱动向服务端发起取消。其他驱动依靠调用超时、取消本地等待和连接回收。取消不保证已经发送的写操作回滚，尤其是自动提交的 DDL 和非事务型命令。

默认对 SQL 进行语句检查，数据查询使用数据库只读事务。Redis 与 MongoDB 只开放选定命令。在受信工程启动时增加 `--allow-database-write` 才允许改变数据，autonomous 也需显式单独开启。数据库权限应由服务端独立控制，特别是自定义函数及其副作用。

如果刚提交 Oracle 表结构变更，新的只读事务可能遇到 `ORA-01466`。仅在这个错误下，Rivo 在原超时范围内等待 1 秒、2 秒，各尝试一次新快照。取消请求会中断等待。DML 和 DDL 不自动重试。

## 读取对象结构

1. 在同一 MCP 服务中调用 list_database_schemas。保留返回的 databaseName 和 schemaName，空字符串也照传。
2. 对 isIntrospected 为 false 的目标调用 introspect_schema。缓存按工程、连接版本和命名空间隔离，写操作后失效。其他会话改变结构后可再次调用 introspect_schema 立即刷新。普通对象查询复用上次成功读取的结构，最长缓存 15 分钟。
3. 用 list_schema_object_kinds 获取 kind 代码，再用 list_schema_objects 过滤。get_database_object_description 返回可读的列类型、约束和索引。MongoDB 集合字段及 Redis Hash 字段为样本。Redis 按游标扫描，当前每次读取结构最多 10,000 个 UTF-8 键。
4. 需要数据时，再用 preview_table_data。tableName 使用列表里的非限定名。maxRowCount 必须在 1–1000 之间。SQL 和 MongoDB 预览最多缓存 10,000 行。大表导出应另用带筛选的 execute_sql_query。

PostgreSQL 列出本次连接的数据库与其可见 schema。MySQL 和 Oracle 用空 databaseName，将数据库或属主放在 schemaName。MongoDB 和 Redis 使用空 schemaName，databaseName 分别是库名与数字编号。服务器端授权仍然有效。当前未覆盖所有特有的对象类别和元数据。例如 Oracle 的部分默认表达式只标记为已存在。

PostgreSQL 读取对象、字段、约束和索引时共用一个可重复读的只读事务。读取期间外部删表可能导致对象编号失效或缺少定义。只有内置的只读结构查询会在这种情况下重试。每次重试都重新开启事务并读取完整结构，最多重试五次，依次等待 5、10、20、40、80 毫秒。所有尝试共用请求的原始截止时间，取消请求也会结束等待。只有完整读取成功后才替换缓存。用户 SQL 和写入不经过这条重试路径。

## 交换文件

* 用 inspect_import_file 读取工程内文件的绝对路径。支持 CSV 等分隔文本、JSON、JSONL、Excel 和 Parquet。文件解码和列名规范化在预览时完成。使用 resultSet.columns 的名称映射，避免把原始的重名列混为一列。文件超出缓存限额时请分批处理。
* 用 `inspect_import_query` 查看同一工程中 `execute_sql_query` 或 `inspect_import_file` 返回的快照，调整 `sampleRowLimit` 可改变样本行数。文件预览沿用首次检查的内容、列名、格式和警告。要读取磁盘上的新版本，请再次调用 `inspect_import_file`。文件编号不能作为 `fetch_query_result` 和 `export_query_result` 的查询编号。
* 严格模式的文本预览显示前 20 行，最多 4,096 个字符。文件首次取样的行数上限由 `sampleRowLimit` 决定，再次取样的窗口取首次上限与 1,000 的较大值。样本达到约 1 MiB 时提前结束。对于没有被筛掉的记录，导入使用完整的受限快照。在首次只取 1 行后，已用 1,204 行的 CSV 核对 PostgreSQL 和 MySQL 的落库结果。
* 严格模式下，显式指定 `csvFormat` 时用第一个记录的列数匹配后续记录。预览省略列数不同的记录。如果有省略，`import_data` 会在写入前拒绝该快照并返回省略的记录数。可以先修正源文件，或在增强模式下重新检查。增强模式以最大列数对齐，保留所有记录，短行补空值并返回警告。
* 空的 `valueSeparator` 表示每条记录只有一列，列内的逗号会保留。严格模式下，如果唯一的一列又指定为行标题，结果会保留行数，列名和每行的值均为空数组。只含标题的文件没有可导入列。显式空 `quoteEscape` 会在兼容预览中关闭引号识别。
* 分隔文件的明确设置优先。全是文本的 CSV 默认保留第一行作为数据，首行是列名时传 `firstRowIsHeader=true`。严格模式中，文件只有 LF 而声明了 CRLF 时不会按 LF 分行。遇到真实 CRLF 分隔的数据会保留实际记录。文本预览统一显示 LF。US-ASCII 遇到非 ASCII 字节会报错。ISO-8859-1 和 Windows-1252 独立解码。
* 每个工程最多缓存 24 组结果，保存期 15 分钟。行列、预览、警告、格式和原查询等按 48 MiB 合计限额淘汰旧快照。服务重启后需要重新获取编号。
* 严格模式沿用 IDEA 的 19 条导出器描述，其中 CSV 有两条。按名称导出时选择可配置表头的 CSV。增强模式列出 18 个唯一名称。
* 用 list_data_extractors 选择导出名称，调用 export_query_result。fileName 只有文件主名，工具根据格式附加扩展名。默认 preview 为 true，仅输出第一页并在主名后增加 _preview。预览同样会创建文件。preview 为 false 时导出缓存的全部行。路径固定为工程根目录，不会覆盖文件或跟随符号链接。
* 例如从 PostgreSQL 获得结果后，传入 `{"resultSetId":"qr_…","extractorName":"CSV","exportConfig":{},"fileName":"people"}`。本地导出器用 Rust 实现。SQL 文本中的表名取自 fileName，使用前请核对方言、主键和目标表。没有列来源信息的查询将按选择的列原样导出。请勿直接执行不可信查询结果生成的脚本或用会执行公式的应用程序打开不可信 CSV 文件。

Parquet 需要 DuckDB CLI 2.0 或更新版本。在系统 PATH 上提供 duckdb，或把 RIVO_DUCKDB 设置为受信任的可执行程序绝对路径。文件先复制到独立临时目录，仅允许读取该副本。进程禁用扩展自动加载，限制运行时长、内存配置和输出，结束后回收临时目录。

## 跨库查询

execute_cross_db_query 接受一个 DuckDB 查询。每个 dg_cross 使用精确连接名、单引号包围的查询和可选的 search_path。查询内部单引号写两次。示例使用两个不同数据源。

```sql
SELECT p.name, s.score
FROM dg_cross('PostgreSQL', 'select id, name from people where name = ''Ada''',
              search_path := 'rivolab.demo') AS p
JOIN dg_cross('MySQL', 'select id, score from people') AS s ON p.id = s.id
```

每个子查询都经过只读检查。连接按顺序读取，因此各库没有共同的事务快照。先在各库筛选数据，最多允许 16 个输入，合计不超过 32 MiB。外层查询只接受 dg_cross、子查询和本地 CTE，禁用 DuckDB 外部访问。不会在进程间共享工作空间。精度大于 38 的小数、数据库专有类型和特殊日期可能需要在子查询里转换为文本。

## 导入数据

1. 只在受信任的工程中启用 `--profile development --allow-database-write`。先用 inspect_import_file 或 inspect_import_query 取得 resultSetId、列名和样本。文件使用当次快照，单连接查询会在导入时重新执行并检查结果列。跨库结果可先导出为文件。
2. 目标为 PostgreSQL、MySQL InnoDB 或 Oracle 的已有表。用 introspect_schema 和 get_database_object_description 核实列、类型、可空性与默认值。每个源列要么映射一次，要么在 excludedSourceColumns 中排除。不能给计算列赋值。
3. 调用 import_data。例如以下输入将源文件中的标题写到 name，跳过来源备注。

```json
{
  "resultSetId": "fr_replace",
  "target": {
    "connectionId": "replace",
    "databaseName": "rivolab",
    "schemaName": "demo",
    "tableName": "people"
  },
  "columnMappings": [
    {"sourceColumn": "code", "targetColumn": "id"},
    {"sourceColumn": "title", "targetColumn": "name"}
  ],
  "excludedSourceColumns": ["note"]
}
```

导入器先检查映射与连接版本，再执行参数化插入。成功行在事务末尾提交。可恢复的转换和约束错误按记录序号报告，表头算一条。错误文件只写编号、简要原因与错误码。多行单元格会导致记录序号与文本行号不同。若 rowsFailed 大于零，应只修复并重试失败行。遇到中断或超时，先核对目标数据。

insertInconvertibleAsNull 默认关闭，支持常用整数、浮点数、日期、布尔、JSON 和限长字符串的基础转换。特殊类型由服务器判定。更改连接后须重新获取查询和结构元数据。在 Oracle 的测试中，重复主键记为单行失败，其他有效行提交。没有归类为可恢复错误的数据库异常会中止本批次并回滚。

### 独占锁与外键

默认执行普通导入。只有用户明确要求暂停外键检查并锁表时，才在请求顶层添加以下字段。提供 options 时，两个布尔值都要写明。

```json
{
  "options": {
    "insertInconvertibleAsNull": false,
    "disableConstraintsAndLockTable": true
  }
}
```

此操作可能阻塞其他会话的读取和写入。导入后**不会重新校验**已插入行的外键，可能留下孤立记录。请先备份，选在受控维护时段执行，核对父表和子表再恢复业务。唯一键、非空和 CHECK 约束仍然生效。

* PostgreSQL 仅接受普通表。在事务中取得 ACCESS EXCLUSIVE 锁，临时停用目标表上检查插入的外键触发器，并在提交前恢复原模式。业务触发器照常执行。服务器通常仅允许超级用户修改系统触发器，权限不足会导致整批回滚。不要为日常导入授予额外权限。
* MySQL 仅接受 InnoDB。连接需要 LOCK TABLES 等权限。使用单独连接取得 WRITE 锁，foreign_key_checks 只在本次会话关闭检查。这也影响该会话中触发器执行的语句。会话结束时释放锁并丢弃设置。
* Oracle 的约束 DDL 会隐式提交。本选项为 true 时，在写入前返回错误。

发现重复键等可恢复的行错误时，仍按普通导入的规则提交合格行。取消或超时会尝试中断服务器的当前语句。若中断和提交恰好重叠，客户端可能无法获知提交结果，重试前请先核对目标。
