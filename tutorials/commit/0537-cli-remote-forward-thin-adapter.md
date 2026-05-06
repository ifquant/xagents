# 0537 CLI `remote-forward` thin adapter

这次提交把 Phase 39 再往前推进了一小步，但仍然坚持同一个约束：CLI 只做 thin adapter，不重新发明 remote control 语义。

新增命令：

```bash
xagents-cli remote-forward /path/to/request.json
```

它读取一份 transport-neutral `RemoteControlRequestEnvelope` JSON，调用 runtime 现有的 `forward_remote_control_request(...)`，再把 `RemoteControlResponseEnvelope` pretty-print 到 stdout。

后续 review-fix 需要补一句更严格的话：这不是“所有 remote request kind 都能从独立 CLI 调通”的承诺。当前它只适合 standalone-safe、持久化边界可解析的 request kind；依赖 live runtime ownership 的 attach / reconnect / attached lease request 会被 CLI 直接拒绝。

## 为什么这一步现在合适

前面的主线已经把 Phase 37 的 manager-side contract 落稳了：

- `RemoteControlRequestEnvelope`
- `RemoteControlResponseEnvelope`
- `RemoteControlRequestRecord`
- `RemoteControlSessionSnapshot`
- runtime 里的 admission / registry / forwarding shell

这时候如果 CLI 还只停在：

- `remote-snapshot`
- `remote-request`

那它只是 transport-neutral contract 的只读消费者。还缺一条真正的“写入但不变形”的适配面。

`remote-forward` 正好补上这个缺口，而且不会把 CLI 推回专用 helper 语义。但这个“写入”仍然要分边界：能够从独立 CLI 可靠调通的，只能是那些不依赖进程内 live runtime ownership 的 request。

## 这次改了什么

### 1. 新增 `remote-forward` 子命令

CLI 现在可以直接消费一份 request envelope JSON：

```bash
cargo run -p xagents-cli -- remote-forward /tmp/request.json
```

命令行为很窄：

1. 读文件
2. 反序列化 `RemoteControlRequestEnvelope`
3. 调 runtime `forward_remote_control_request(&request).await`
4. pretty-print `RemoteControlResponseEnvelope`

这一步没有新增 CLI 自己的 request builder，也没有把 envelope 拆成几十个命令行 flag。

review-fix 后，这里还多了一层 preflight：

- `CancelSession`
- `ApprovePendingToolApproval`
- `DenyPendingToolApproval`

这些 standalone-safe request kind 允许 forward。

而以下 live-runtime-only request kind 会被 CLI 直接拒绝：

- `AttachController`
- `AttachViewer`
- `ReconnectController`
- `ReleaseAttachedReconnect`
- `InterruptAttachedReconnect`
- `DeferredCancelAttachedReconnect`

### 2. 继续保持 transport-neutral

这次最重要的不是“又多了一个命令”，而是这条命令的边界：

- 输入直接是 `RemoteControlRequestEnvelope`
- 输出直接是 `RemoteControlResponseEnvelope`
- CLI 不拆 actor role / target / payload
- CLI 不暴露 runtime-only handle

也就是说，CLI 没有重新定义 contract，只是把 Phase 37 已经稳定的 contract 贯通到了表层。

### 3. focused tests 补齐

这次新增的 CLI tests 只围绕这条 thin adapter：

- help 文案能看到 `remote-forward`
- response pretty JSON 能 round-trip
- 用真实 pending approval fixture 走通一次 `ApprovePendingToolApproval` remote forward
- `AttachViewer` 这类 live-runtime-only request 会被 preflight 拒绝
- malformed JSON 会返回清晰错误
- missing file 会返回清晰错误

这里故意没有去做更多专用 remote subcommand，因为那会重新把 CLI 推成语义拥有者。

## 为什么不用一堆专用 flag

一种很常见的错误做法是直接加：

- `remote-approve --session-id ... --call-id ...`
- `remote-attach-viewer --session-id ...`
- `remote-cancel --session-id ... --generation ...`

这样当然“更好用”，但代价也很明显：

- CLI 会先把 transport-neutral contract 重新拆成自己的一套参数面
- 后续 contract 演进时，CLI 要持续同步这些局部 helper 语义
- 表层 adapter 会反过来驱动底层 contract 的设计

这和当前主线方向是反的。

`remote-forward` 选择的路线是：

- 先让 contract 原样可达
- 只让 standalone-safe contract 原样可达
- 再决定未来是否需要更高层的人类友好包装

这更符合 “mainline semantics first, thin adapters later”。

## 进程内 registry 的现实边界

这次还顺手把一个容易误解的地方写清楚了：

- `remote-request`
- `remote-snapshot.requests`

这两块当前看到的是 runtime 进程内的 manager-side registry，不是持久化数据库。

所以独立 CLI 调用时：

- `remote-snapshot` 仍然可以读到 session 级 boundary / control request
- 但 `requests` 列表不会自动复原之前某个 CLI 进程里登记过的 remote request
- `remote-request <request-id>` 也不应被理解成跨进程可稳定查询的历史 request store

这一步不靠 CLI 掩盖，而是直接把边界写明。

## 这次怎么验证

我跑过：

```bash
cargo test -p xagents-cli --bin xagents-cli
cargo fmt --check
git diff --check
```

## 一个补充知识点

当 CLI 需要暴露一个还在演进中的远端控制面时，最稳的第一刀通常不是设计“最终的人类命令”，而是：

1. 先把 transport-neutral contract 原样接出来
2. 用 focused tests 锁住 I/O 边界
3. 再根据真实使用压力决定要不要包更高层命令

这样可以最大限度避免“CLI 先定死，底层被迫配合”的倒置关系。
