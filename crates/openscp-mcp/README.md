# OpenSCP MCP 服务端

`openscp-mcp` 是一个本地 stdio 子进程。它链接 [OpenSCP SDK](../openscp-sdk/INTERFACES.md)，无需桌面程序、游戏、账号或模型密钥。模型由 MCP 客户端选择。服务端只提供工具，不监听网络端口。

## 构建与接入

在 SDK 仓库根目录构建。开发时也可以省略 `--release`，可执行文件随之位于 `target/debug`。

```sh
cargo build --locked -p openscp-mcp --release
```

使用支持 stdio 的客户端，将 `command` 换成本机构建结果的绝对路径。以下示例只允许两项操作。

```json
{
  "mcpServers": {
    "openscp": {
      "command": "D:/path/to/openscp-mcp.exe",
      "args": ["--locale", "zh-CN", "--allow", "openscp.format.probe@1", "--allow", "openscp.map.validate-routes@1"]
    }
  }
}
```

启动参数由宿主配置。每次修改授权、语言或地图包后重新启动此子进程。

| 参数 | 含义 |
|---|---|
| `--allow ID@主版本` | 可重复。默认拒绝全部工具。未知版本或未绑定地图包的地区读取工具会导致启动失败。 |
| `--allow-read` | 授权当前所有已注册的只读工具，与 `--allow` 互斥。需要固定范围时逐个指定 ID。 |
| `--map-package PATH` | 在启动时打开一个本地地图包并注册地区读取。此参数本身不授予权限。使用期间不要覆盖该文件。 |
| `--locale zh-CN` 或 `--locale en-US` | 切换 SDK 工具描述，默认英文。 |
| `--timeout-ms N` | 单次调用的协作式截止时间，1 至 300000 毫秒，默认 30000。 |

要读取地图包，将上例的 `args` 改为 `["--map-package","D:/maps/region.package","--allow","openscp.map.list-regions@1"]`。模型只能查询该包的地区摘要，无法指定或切换本机路径。

## 可调用工具

| 授权项 | MCP 名称 | 参数示例 |
|---|---|---|
| `openscp.format.probe@1` | `openscp_format_probe_v1` | `{"prefix":[68,66,80,70]}` |
| `openscp.resource.identity@1` | `openscp_resource_identity_v1` | `{"type":1,"group":42,"instance":1}` |
| `openscp.map.validate-routes@1` | `openscp_map_validate-routes_v1` | `{"routes":[{"entryId":24789770,"vertices":[[0,0,0],[64,0,0]]}],"smooth":true}` |
| `openscp.map.list-regions@1` | `openscp_map_list-regions_v1` | `{}` |

接入新工具时，在 SDK 或宿主中注册 `ToolSpec` 和执行器。服务端通过 `sdk_tools()`、`ToolContext::grant/list/bind/execute` 统一处理版本、参数、授权、执行和回执。仅允许 `ToolEffect::Read`。工具名称和输入输出 Schema 直接来自已授权的描述符。

## 协议与验证

- 每行一个 UTF-8 JSON-RPC 消息，单条请求最多 256 KiB。标准输出只发送协议消息，帮助和诊断使用标准错误。输入流关闭后等待已接收的调用结束并退出。
- 支持 [2026-07-28 的逐请求版本声明和发现](https://modelcontextprotocol.io/specification/2026-07-28/server/discover) 与 [旧版握手](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)（2025-11-25、2025-06-18、2025-03-26、2024-11-05）。仅声明 tools。支持 `ping`、`tools/list`、`tools/call`、`notifications/cancelled`。每进程最多 4 项并发，每秒最多 32 次调用。
- 成功返回 JSON 文本。支持结构化结果的客户端同时收到与工具输出 Schema 一致的 `structuredContent`。未授权工具与未知工具均返回 `-32602`，参数校验及执行失败使用 `isError: true` 和 SDK 错误代码。取消只影响目标调用，协作式停止，取消后不再发回该调用的结果。
- `cargo test --locked -p openscp-mcp` 通过实际子进程验证协议、权限隔离、异常恢复和合成地图包。地图校验范围仅限离线读取和交通编码回读。
