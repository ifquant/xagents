## 背景

前几个 Phase 26 小切片已经把 waiting-for-approval 这条边界逐步做成了 runtime 内可见的 control surface：

- 可以按 `session_id` 检查当前是不是 live
- 可以检查 persisted 的 pending approval boundary
- 可以拿到 `PendingToolApprovalHandle`
- 可以在真正 approve / deny 之前，typed 地检查这个 handle 现在是否还可解析

但到这一步为止，pending approval 仍然只有旧身份语义：调用方真正 resolve 时，还是靠 `session_id + call.id`。这在行为上没问题，可是 control-plane 身份本身还不够完整，因为“这个审批请求”缺少一个独立 id。

这次提交补的就是这个最小身份切片：先把独立 `request_id` mint 出来、持久化下来、并在 runtime inspection/handle 里显式暴露出来，但**故意不**在这一提交里改 approve / deny 的真实解析语义。

## 主要目标

这次提交只做一件事：

- 给 pending approval boundary 增加独立 `request_id`

并且明确控制范围：

- `request_id` 会在 runtime 进入 `WaitingForApproval` 时 mint
- 它会通过 snapshot / session resume / runtime inspection handle 保留下来
- 现有 approve / deny API 仍然继续使用 `session_id + call.id`
- resolution inspection 仍然继续报告 call-id stale，而不是切到 request-id admission
- 不做 CLI
- 不做协议 / schema 外部面
- 不做 bridge / reconnect

## 改动概览

这次改动涉及 3 个层面。

第一层是 `crates/core`：

- 新增独立 id 类型 `PendingToolApprovalId`
- 在 `PendingToolApproval` 上加 `request_id`
- 用 `#[serde(default)]` 保持向后兼容

这里的关键点是：为了兼容旧 snapshot、旧事件恢复路径，以及“只有事件、没有 snapshot”的场景，`request_id` 不是强制字段。旧数据反序列化后会得到 `None`，而不是失败。

第二层是 `crates/runtime`：

- runtime 真正进入 `WaitingForApproval` 时 mint `request_id`
- 写入 waiting snapshot
- 后续 `inspect_pending_tool_approval(...)` 和 `PendingToolApprovalHandle` 会把它带出来

这说明 `request_id` 的“出生点”不是普通 `ToolCallRequested` 事件，而是更精确的 persisted approval boundary。这样更符合这次切片的语义：它代表的是“等待审批请求”这个 runtime boundary，而不是任意 tool call。

第三层是 `crates/session`：

- snapshot resume 会保留这个 `request_id`
- 只有事件的恢复路径仍然会给出 `request_id = None`
- 旧 snapshot 缺少该字段时仍能正常恢复

这样就把兼容契约说清楚了：

- 新 waiting boundary: 有 `request_id`
- 旧 snapshot: 没有也能恢复
- event-only 恢复: 明确可能没有 `request_id`

## 关键知识

### 1. “先可见，再切解析语义”是更安全的身份演进方式

很多控制面身份改动最危险的地方，不是“多了一个 id”，而是“太早把 resolver 从旧身份切到新身份”。因为一旦 resolve admission 也改了，所有 approve / deny / stale 检查 / resume 恢复路径都会同时受影响。

这次提交刻意只做到：

- 先 mint request id
- 先持久化 request id
- 先把 request id 暴露给 inspection / handle

但暂时不改：

- approve / deny 真正匹配谁
- resolution inspection 用谁判断 stale

这样下一步如果要把 resolver admission 从 `session_id + call.id` 切到 `request_id`，风险面会小很多，因为“身份可见性”已经先被验证过了。

### 2. `#[serde(default)]` 是这类持久化演进的基本保险丝

这里给 `PendingToolApproval.request_id` 加的是向后兼容字段。对这种会被 snapshot 持久化、又会被老数据恢复的结构，最重要的是：

- 新代码读老文件不能炸
- 老事件恢复路径不能被误判成坏数据

所以这里不用“强制必须存在”的字段，而是把缺省语义明确成 `None`。之后上层 API 再根据 `Some(...)` / `None` 决定怎样暴露或解释这个身份。

## 补充知识

### 1. request id 的 mint 点要选对

如果在 `ToolCallRequested` 事件里就生成 request id，会把“普通 tool call 请求”和“真正进入 waiting approval boundary”这两个时刻混在一起。

这次选择在 runtime 决定进入 `WaitingForApproval` 时 mint，语义更干净：它对应的是一个被持久化下来的审批请求边界，而不是任意一次工具调用尝试。

### 2. 兼容测试最好分别覆盖 snapshot 和 event-only

只测“新数据能跑”是不够的。这里还专门测了两类兼容场景：

- snapshot-backed waiting boundary 会保留 request id
- 只有事件日志、没有 snapshot 的恢复路径会显式得到 `None`

这样后来人一看测试就知道：`request_id` 现在已经是正式身份，但还不是所有历史路径都保证一定存在。

## 验证

这次提交按要求运行：

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test -p xagents-core --lib
```

## 未覆盖项

这次**没有**覆盖下面这些后续工作：

- approve / deny 改成按 `request_id` 解析
- resolution inspection 改成按 `request_id` 判断 stale
- CLI 暴露 pending approval request identity
- 跨进程 bridge / reconnect / protocol request identity

所以要记住这次的真实结论：

- `request_id` 现在已经被 mint / persist / surface
- 但 resolver admission 仍然还是 `session_id + call.id`
