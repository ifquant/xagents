# 0530: tool cancel lineage

这次提交继续推进 Phase 38，但仍然没有直接跳进“多工具并发执行”。

范围故意收得很窄：

- 不改 CLI
- 不改 remote transport
- 不发明新的 tool batch protocol

只补一条更基础、也更容易在 replay 里出问题的边界：

- **当正在运行的 tool 被 session cancel 打断时，事件流必须保留显式的 tool-level cancelled lineage**

也就是不能只看到 `SessionCancelled`，却完全看不到当前 tool 是如何结束的。

## 这次改了什么

### `crates/runtime/src/lib.rs`

这次把运行中 tool 的取消分支收回到了和普通 tool failure 更接近的事件路径。

之前有两类分支会直接返回 cancelled session handle：

1. runtime 主循环里，工具 future 被取消句柄打断后直接返回 `cancelled_handle(...)`
2. pending approval 在 approve 之后真正执行 tool 的路径里，也有同样的直接返回分支

这样会带来一个问题：

- session replay 最终能看见 `SessionCancelled`
- 也能知道 session 已经结束
- 但当前这次 tool execution 是“执行失败”“超时”“用户取消”还是“别的 stop 路径”，并不在 tool boundary 上明确

这次改成：

- 在这些 cancelled 分支里，先持久化
  - `ExecutionEvent::ToolCallFailed { error.kind = ToolErrorKind::Cancelled }`
  - 如果有 `task_step_id`，也同步写 `TaskStepFailed`
- 然后再沿现有 cancelled session 终态路径返回

这样 replay 里会同时保留：

- tool-level cancelled failure
- session-level cancelled boundary

它们各自表达不同层次的事实，不再让 replay 只能靠最终 session state 倒推。

### 没做什么

这次**没有**强行改掉当前 immediate cancel 的并发时序。

现有 runtime 里，`cancel_session(...)` 这条控制面会先落 `SessionCancelled`，而运行中的 tool future 稍后才会回报 `Cancelled`。

如果为了让 `ToolCallFailed(cancelled)` 一定排在 `SessionCancelled` 前面，就需要重写更深的 cancel resolution 协调逻辑。这已经超出这次窄切片。

所以本次只承诺两件事：

1. cancelled tool 的显式 lineage 不会丢
2. cancelled tool 不会再伪造 `ToolCallCompleted`

## 为什么这一步重要

Phase 38 当前有两个方向：

- richer stop lifecycle
- richer tool orchestration

很多时候，真正先坏掉的不是“并发调度”，而是 **边界事实没记清楚**。

如果一个 in-flight tool 被取消后，事件流只剩：

- `started`
- `SessionCancelled`

那么后面的 replay、trace、manager-side 解释都会缺少一层关键语义：

- 这不是“tool 没跑到 completion”
- 也不是“普通 tool failure”
- 而是 **tool execution 被 cancel lineage 截断**

所以这次先把 cancelled tool boundary 写清楚，再继续推进后面的 tool batch / ordering / concurrency，会更稳。

## 这次补了哪些测试

直接扩了现有三条 in-flight cancel 回归测试：

- `cancel_session_interrupts_in_flight_approved_tool_call`
- `cancel_session_interrupts_first_turn_before_snapshot_exists`
- `cancel_session_interrupts_in_flight_continue_session_tool_call`

新增断言集中在同一件事上：

- started stdout chunk 已经出现
- 事件流里存在 `ToolCallFailed { kind = Cancelled }`
- 同时存在 `SessionCancelled`
- cancelled tool 后面不会再出现 `ToolCallCompleted`

这比只断言“最终 state 是 Cancelled”更接近真实 orchestration 语义。

## 一条实用经验

在带并发取消的 runtime 里，**session-level 终态** 和 **tool-level 终态** 不是同一层事实。

即使它们最终都导向 “cancelled”，也不应该只保留更高层那个答案。

更高层的 `SessionCancelled` 告诉你：

- 整个会话被终止了

而更底层的 `ToolCallFailed(cancelled)` 告诉你：

- 当时具体是哪一次 tool execution 被截断

两层都保留，后续 replay / manager / trace 才不会失真。

## 验证

跑过：

```bash
cargo test -p xagents-runtime --lib cancel_session_interrupts_in_flight_approved_tool_call -- --nocapture
cargo test -p xagents-runtime --lib cancel_session_interrupts_first_turn_before_snapshot_exists -- --nocapture
cargo test -p xagents-runtime --lib cancel_session_interrupts_in_flight_continue_session_tool_call -- --nocapture
```

后续同提交还会再跑 crate 级验证、`cargo fmt --all --check` 和 `git diff --check`。
