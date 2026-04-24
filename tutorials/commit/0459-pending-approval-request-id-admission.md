## 背景

上一提交已经把 pending approval 的独立 `request_id` 补齐了：

- runtime 进入 `WaitingForApproval` 时会 mint `request_id`
- snapshot / resume / inspection handle 都会把它保留下来

但那时还只做到了“identity visibility”。真正的 `PendingToolApprovalHandle` admission 仍然沿用旧规则，继续按 `call.id` 判断当前 handle 是否还指向同一个 waiting boundary。

这次提交补的是下一小步语义收口：

- 让 handle admission 变成 request-id-first

同时继续保持向后兼容：

- 如果当前 pending approval 和 inspected handle 两边都有 `request_id`，就比较 `request_id`
- 否则回退到 `call.id`

## 主要目标

这次提交只处理 runtime 内部的 handle admission 语义，不碰更大的外部面：

- 不改 `approve_pending_tool_call(...)`
- 不改 `deny_pending_tool_call(...)`
- 不改 CLI
- 不改 protocol / bridge
- 不改跨进程 reconnect

换句话说，这次只是把“handle-based inspection / handle-based approve / handle-based deny”统一到新的 admission 规则上。

## 改动概览

本次核心改动集中在 `crates/runtime/src/lib.rs`。

首先，加了一个内部 matcher/helper，专门负责回答：

- 这个 `PendingToolApprovalHandle` 现在还和当前 waiting boundary 对得上吗？

规则是：

1. 如果当前 pending approval 和 inspected handle 两边都带 `request_id`
2. 那就优先比较 `request_id`
3. 否则回退到 `call.id`

然后把这条 matcher 接到了 3 个地方：

- `inspect_pending_tool_approval_handle(...)`
- `approve_pending_tool_approval_handle(...)`
- `deny_pending_tool_approval_handle(...)`

这样 inspection 和真正 resolve 走的是同一条 admission 规则，不会再出现“inspect 觉得可用，但 approve/deny 走了另一套判断”的分裂。

## 关键知识

### 1. request-id-first 不等于 request-id-only

这次不是把 `call.id` 彻底废掉，而是把它降级成兼容兜底。

这么做的原因很直接：

- 新 snapshot-backed waiting boundary 现在已经有 `request_id`
- 但 legacy snapshot 或 event-only 恢复路径里，`request_id` 仍然可能是 `None`

所以如果直接切成 request-id-only，会把老数据路径一下子打断。更安全的做法是：

- 新路径优先用 `request_id`
- 老路径继续允许 `call.id` fallback

### 2. handle admission 和 raw API admission 要故意分开

这次有一个很容易混淆的点：

- handle-based approve / deny 现在先做 request-id-first admission
- 但 raw `approve_pending_tool_call(...)` / `deny_pending_tool_call(...)` 仍然还是纯 `call.id`

这是刻意的分层：

- handle surface 已经有更强的 identity，应该先用它
- raw API 还是旧 public surface，这次不改签名，也不改语义

因此 handle helper 在验证通过后，仍然只是把“当前 waiting boundary 的 call.id”交给现有 raw API 去执行。

## 补充知识

### 1. 为什么 stale 结果名字还叫 `StaleCallId`

虽然 admission 已经优先比较 `request_id`，但当前 public typed result 里仍然沿用了 `StaleCallId` 这个名字。

这是因为这次切片只改 admission 语义，不额外扩张 public result type。对当前调用方来说，最重要的是：

- handle 现在不再被认为可解析

至于它究竟是 request id stale 还是 call id stale，这次通过 matcher 先保证语义正确，再把更细的 public 结果命名留给后续是否有必要继续拆分。

### 2. event-only `MissingSnapshot` 仍然保留

event-only pending approval 没有 snapshot，就没有 `task_id`，也不能走完整的 pending approval resume/resolve 链路。

所以即使它在 fallback 规则下能通过 `call.id` 对上，typed inspection 仍然应该继续返回：

- `MissingSnapshot`

这说明“identity 能对上”和“当前 runtime boundary 足够完整到可以安全 resolve”是两件不同的事。

## 验证

这次按要求运行：

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

这次没有覆盖下面这些后续工作：

- raw `approve_pending_tool_call(...)` / `deny_pending_tool_call(...)` 改成 request-id admission
- 把 `StaleCallId` 进一步拆成更细的 request-id stale / call-id stale typed 结果
- CLI 暴露 request-id-based control
- bridge / protocol / reconnect 对齐 request identity

这次提交的准确结论是：

- `PendingToolApprovalHandle` 现在已经是 request-id-first admission
- legacy snapshot / event-only 仍然可以 fallback 到 `call.id`
- raw call-id APIs 仍然保持原样
