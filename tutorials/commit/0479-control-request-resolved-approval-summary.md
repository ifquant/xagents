# 0479: 把 resolved pending approval 也投影进 control request

这次提交继续推进 `Phase 34`，但仍然保持窄切片。

上一刀已经把两类边界收成统一 `ControlRequestRecord`：

- active pending approval
- cancelled session summary

这还不够。因为只要一个 pending approval 被 approve 或 deny，统一 inspection 就又会退回到“看不见这个 request 是怎么结束的”，调用方还是得回到零散事件或 boundary enum 里找答案。

所以这次只补一个明确缺口：

- resolved pending approval summary

## 这次具体补了什么

### 1. `ControlRequestResolutionSummary` 增加最小 resolved approval 语义

这次没有扩一大套未来枚举，只加了当前切片真正需要的两种结果：

- `Approved`
- `Denied { reason }`

保留已有：

- `Cancelled { reason }`

这样 `ToolApproval` request 现在已经能表达三种最直接的结束方式，而不需要把 approve / deny 的细节继续埋在事件流里。

### 2. `session` 现在会优先投影 resolved pending approval

在 `crates/session/src/lib.rs` 里，这次补了两层 projection：

- 从 events 中找出最近一次 pending approval 的 resolved outcome
- 如果 waiting snapshot 先落盘、后续事件里才出现 approve/deny/cancel，也能从 snapshot + 后续事件恢复 resolved summary

当前覆盖：

- `ToolCallApproved` -> `Approved`
- `ToolCallDenied` -> `Denied { reason }`
- pending approval 遇到 `SessionCancelled` -> `Cancelled { reason }`

这里最重要的不是“又多了几条测试”，而是 `SessionRecord::inspect_control_request()` 现在不再只会返回：

- open pending approval
- 或 cancelled session summary

而是能在 pending approval 已结束后，继续把它投影成 resolved `ToolApproval` request。

### 3. `runtime` 不再把 cancelled boundary 一律压成 `SessionCancel`

上一刀里，runtime 在 `inspect_session_control_boundary(...) == Cancelled` 时，默认更偏向 `SessionCancel` summary。

这次改完后，如果底层 `SessionRecord::inspect_control_request()` 已经能识别出“这其实是一个 resolved pending approval overlap”，runtime 会优先返回那个 `ToolApproval` resolved record，而不是把它重新压扁成 `SessionCancel`。

这一步很关键，因为它说明 control request model 已经开始主导解释顺序，而不是继续让 boundary enum 抢语义优先级。

## 这次没有做什么

这次仍然没有做：

- raw `approve/deny/cancel/interrupt` API 重构
- stale / ownership / boundary rejection 的完整 matrix
- CLI 新输出
- websocket / bridge / remote transport

也就是说，这次补的是 resolved summary projection，不是 resolver redesign。

## 为什么这是合理的第二刀

如果在第一刀之后直接去做统一 resolver，会立刻碰到：

- current same-process API 兼容
- reconnect ownership authority
- session cancel / interrupt admission
- transport-neutral vs transport-specific contract

那一刀会变大很多。

相比之下，先把 “request 如何结束” 这件事补完整，收益更直接：

- session replay 可以回答 resolved pending approval outcome
- runtime inspection 可以稳定复用这个结果
- 后面做 resolver redesign 时，不需要先补 projection consumer

## 验证

这次仍然按窄切片验证：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-session --lib
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

## 这一步之后的状态

到这里，统一 `ControlRequestRecord` 已经能覆盖：

- active pending approval
- resolved pending approval:
  - approved
  - denied
  - cancelled overlap
- cancelled session summary

下一刀如果继续推进，最自然的方向就不是再补 projection，而是开始把 approve / deny / cancel / interrupt 的 resolution path 真正收口到统一 control request lifecycle。
