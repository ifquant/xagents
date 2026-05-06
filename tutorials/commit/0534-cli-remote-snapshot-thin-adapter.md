# 0534 CLI `remote-snapshot` thin adapter

这次提交做的是 Phase 39 的一条很克制的表层适配：不给 CLI 直接加 remote mutate 命令，而是先加一个只读入口，把已经稳定的 Phase 37 remote control session snapshot 暴露出来。

新增命令：

```bash
xagents-cli remote-snapshot <session-id>
```

它会把 runtime 的 `inspect_remote_control_session_snapshot(...)` 结果直接 pretty-print 成 JSON。

## 为什么先做只读入口

前面主线已经把 Phase 37 的几个基础层落稳了：

- transport-neutral request / response / cancel envelope
- manager-side request registry
- request lifecycle record
- session-scoped remote snapshot

这时候如果直接从 CLI 开始做 remote attach / interrupt / forward，风险是很高的，因为表层命令会反过来逼底层 contract 固化。

所以这一步故意选最窄的只读 adapter，有两个目的：

1. 证明 CLI 已经可以吃到 transport-neutral contract，而不是只能吃 runtime 内部 helper。
2. 不提前承诺 remote mutation 的用户交互形态。

## 这次改了什么

### 1. 新增 `remote-snapshot` 子命令

CLI 现在多了一个只读命令：

```bash
cargo run -p xagents-cli -- remote-snapshot <session-id>
```

它不会：

- 注册 remote request
- forward remote request
- attach controller / viewer
- 暴露 live handle 或 reconnect handle

它只做一件事：按 `session_id` 读取 remote control session snapshot。

### 2. 直接复用 runtime 已有 contract

这次没有发明新的 CLI 专用结构，而是直接复用：

- `RemoteControlSessionSnapshot`
- `inspect_remote_control_session_snapshot(...)`

CLI 只负责：

- 调 runtime
- 把结果 `serde_json::to_string_pretty(...)`
- 打到 stdout

这就是典型的 thin adapter。

### 3. README 和主线计划同步

README 里现在补了 `remote-snapshot` 的用法说明，明确它输出的是：

- remote-control boundary summary
- control request summary
- registered remote request lifecycle records

同时主线计划也补了一句，说明当前只新增了只读 adapter，还没有进入 remote mutation surface。

## 这个设计为什么对

### 1. 先暴露 observation，再暴露 mutation

如果 observation 都还没稳定，就急着做 mutation，最后一定会出现：

- 命令名字先定死
- 用户参数先定死
- transport contract 被 CLI 倒逼成型

这次的顺序反过来：

- 先让观察面贯通
- 再决定后续 attach / forward / cancel 的表层形式

这是更稳的工程顺序。

### 2. JSON 输出比“自定义文本行协议”更适合这一层

对于 session handle 这类简单结果，三行文本足够：

- `session_id=...`
- `state=...`
- `final_output=...`

但 `RemoteControlSessionSnapshot` 是明显更结构化的数据：

- 边界 summary
- 可选 control request
- 一组 request records

如果这里硬拼行协议，后面很容易因为字段扩展而不断 break 格式。直接输出 pretty JSON 更适合作为 thin adapter。

## 这次怎么验证

我跑过：

```bash
cargo test -p xagents-cli --bin xagents-cli
cargo fmt --check
git diff --check
```

## 一个补充知识点

当 CLI 只是暴露一个已经存在的结构化 contract 时，最便宜、也最不容易漂移的办法通常不是自己再定义一层 view model，而是：

1. 直接复用原始 typed struct
2. 用 `serde_json::to_string_pretty(...)` 输出
3. 在文档里说明这是一条 contract-facing adapter

只有当用户交互真的需要更高层语义时，才值得再包一层更“人类友好”的表述。
