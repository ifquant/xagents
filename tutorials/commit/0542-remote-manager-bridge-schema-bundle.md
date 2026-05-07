# 0542 remote manager bridge schema bundle

## 背景

上一条 `0541` 切片已经把 Phase 40 的 manager-side bridge message shell 在 runtime 里固定下来了：

- `xagents-core` 有 `RemoteManagerBridgeInboundMessage`
- `xagents-core` 有 `RemoteManagerBridgeOutboundMessage`
- `xagents-runtime` 有 `handle_remote_manager_bridge_message(...)`

但 schema bundle 还停在更早一层，只导出了 remote control envelope / request record / session snapshot。

这会留下一个很具体的断层：

- Rust 侧已经有稳定的 bridge message contract
- `xagents-cli schema` 仍然看不到这两个 contract
- README 里的 schema 文档也还停在 `remote_control_*`

如果后面的 websocket / bridge transport 想先基于 schema bundle 做外部校验、文档生成或 bundle 对齐，就会发现 runtime 已经有 message shell，但 protocol 导出还没跟上。

## 这次切片只做什么

这次是一个很窄的 protocol follow-up：

- 在 `xagents-protocol` 的 schema bundle 末尾追加两个新 entry
- 保持原有 11 个顶层 entry 的顺序不变
- 更新 README 的 schema 文档
- 更新主线计划文字，说明 bridge message contract 现在已经进入 schema bundle
- 补 focused protocol / CLI tests

故意不做：

- websocket transport
- bridge IO loop
- 新的 CLI 命令
- runtime / core 行为改造

## 具体改动

### 1. schema bundle 末尾追加两个 bridge message entry

`crates/protocol/src/lib.rs` 现在把下面两个 key 追加到 `SCHEMA_BUNDLE_CONTRACT` 尾部：

- `remote_manager_bridge_inbound_message`
- `remote_manager_bridge_outbound_message`

对应导出的 Rust contract 是：

- `RemoteManagerBridgeInboundMessage`
- `RemoteManagerBridgeOutboundMessage`

这里刻意保持两个约束：

1. 原有 entry 顺序完全不动
2. 新 entry 只追加在尾部，避免打乱已有 consumer 的稳定顺序预期

### 2. 顶层 schema shape 现在明确有三个 variant entry

之前 README 和 protocol 注释只把 `execution_event` 视为 `oneOf` variant schema。

现在要更新成三项：

- `execution_event`
- `remote_manager_bridge_inbound_message`
- `remote_manager_bridge_outbound_message`

其余顶层 entry 仍然保持 `type = object`。

这一步很重要，因为 inbound / outbound bridge message 本身就是枚举消息，不应该被文档误写成 object-only contract。

### 3. CLI schema 输出也被锁住

虽然这次没有新增 CLI 命令，但 `xagents-cli schema` 是 schema bundle 的直接消费者。

所以测试里额外锁了两件事：

- CLI 输出的 bundle key 集合必须包含这两个新 key
- 解析后的这两个 schema 仍然是 variant-shaped schema，而不是普通 object

这样以后如果有人修改 protocol export 或 CLI pretty-json path，把这两个枚举错误序列化成别的形状，测试会直接报出来。

## 为什么这个切片现在值得做

因为 Phase 40 到这里已经有一条很清楚的分层：

- `core/runtime` 已经稳定了 manager bridge message 语义
- `protocol` 负责把稳定 contract 打包成 schema bundle
- `README` / `xagents-cli schema` 负责把 bundle 暴露给外部消费者

如果第二层没补上，后面的 transport 工作就会再次回到“代码里有 contract，但 bundle / 文档里没有”的半同步状态。

这次补齐以后，至少 bridge message shell 在三个层面上是一致的：

- Rust type
- runtime handler
- schema bundle / README 文档

## 验证

本次实际跑了：

```bash
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli --bin xagents-cli schema_command_output
cargo test -p xagents-cli --bin xagents-cli readme_documents_current_schema_bundle_contract
cargo fmt --check
git diff --check
```

其中重点关注的是：

- protocol contract 顺序测试会锁住“旧 entry 不动，新 entry 只追加到尾部”
- protocol schema 测试会锁住两个 bridge message entry 的 variant shape
- CLI / README 测试会锁住文档和 `schema` 命令继续跟随同一份 contract

## 未覆盖项

这次仍然没有做：

- websocket server/client
- bridge transport framing
- cross-process live forwarding
- richer remote manager attach semantics
- session index / manager daemon / ownership recovery

所以这一步的定位仍然只是：

“把已经稳定下来的 bridge message contract 正式纳入 protocol schema bundle”，而不是开始做 transport 本身。
