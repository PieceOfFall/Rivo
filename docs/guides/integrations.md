# 主机集成

## Chrome DevTools CLI

`get_chrome_connect_cli` 返回可执行文件的绝对路径。`prepare_chrome_auto_connect` 返回当前平台的候选数据目录。这两个工具在受信工程的 development 或 autonomous 模式中可用。Rivo 查询路径时不会运行该程序、连接浏览器或读取用户浏览数据。

可以设置 `RIVO_CHROME_CLI`，指向已有的 `chrome-devtools` 或 Windows 下的 `chrome-devtools.cmd`。显式指定的路径无效时，请求会返回错误，以免静默使用其他版本。未指定时，先查找当前用户 Rivo 工具链目录中的安装，再按 PATH 中的绝对目录顺序查找。Unix 下自动发现会跳过缺少执行权限位的文件。

以下示例使用 Linux、Node 24.22.3 和 npm 11.19.1。只需在使用此集成时安装。选择空目录，以免改动当前工程的依赖。

```sh
prefix="${XDG_DATA_HOME:-$HOME/.local/share}/rivo/toolchains/chrome"
mkdir -p "$prefix"
npm install --prefix "$prefix" --ignore-scripts --omit=peer --no-audit --no-fund \
  --save-exact chrome-devtools-mcp@1.16.0
"$prefix/node_modules/.bin/chrome-devtools" --version
rivo --root "$PROJECT" --profile development call get_chrome_connect_cli '{}'
```

需要自定义首选数据目录时，在启动服务前设置 `RIVO_CHROME_USER_DATA_DIR` 为绝对路径。候选路径不能证明浏览器存在、已启用调试或已经授权连接。只有查询 CLI 位置时需要安装该 CLI。

## Air 会话标题

`air_set_session_title` 的权限来自建立连接的宿主。普通 stdio、HTTP 或 SSE 客户端无法替其他会话设置标题。私有连接可以将标题交给自身的接收端。会话隔离、接收端断开和 Unicode 长度限制见[测试](../../crates/engine/tests/workspace/integrations.rs)。
