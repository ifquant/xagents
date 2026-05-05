# 0531: deferred cancel boundary semantics

这次提交继续推进 Phase 38，但仍然没有直接进入真正的多工具并发调度。

这一刀解决的是一个更基础、也更容易在 orchestration 里被误解的问题：

- **不同 deferred-cancel 入口，打断的是不是同一层边界？**

前一刀已经补了 immediate in-flight cancel 的 tool-level lineage：

- `ToolCallFailed { kind = Cancelled }`
- `SessionCancelled`

但继续往 richer orchestration 推时，很容易不小心把所有 deferred cancel 都当成“取消当前工具”。

这其实不对。

## 这次确认并锁住了什么

### 1. live handle deferred cancel

入口：

- `cancel_after_current_turn(&LiveSessionHandle, ...)`

语义：

- 当前 live tool 还在跑
- cancel 请求会在当前 boundary 被消费
- 这条路径会留下 **显式 cancelled tool lineage**

也就是说，replay 里可以看到：

- 已经开始的 tool output
- `ToolCallFailed { kind = Cancelled }`
- `SessionCancelled`

这条线更接近“当前工具执行被截断”。

### 2. attached reconnect deferred cancel

入口：

- `cancel_attached_reconnect_after_current_turn(&AttachedReconnectHandle, ...)`

### 3. runtime command deferred cancel

入口：

- `dispatch_command(RuntimeCommand::deferred_cancel_attached_reconnect(...))`

这两条线虽然也叫 deferred cancel，但这次测试表明：

- 它们在当前实现里停留在 **boundary-command stop** 语义
- 表现为：
  - worker `TurnCompleted(stop_driver = Command)`
  - `SessionCancelled`
  - 不再消费 follow-up turn

但它们**不会伪造**一条 `ToolCallFailed { kind = Cancelled }`

原因很重要：

- 这不是“当前工具被中途 kill 掉”的同一层事实
- 而是“当前 turn 完成后，在 boundary 上消费 command，把 session 终止掉”

如果把这两类都写成 cancelled tool failure，replay 反而会失真。

## 这次改了什么

### `crates/runtime/src/lib.rs`

没有改生产行为，只强化了测试语义。

新增/调整的断言分三类：

1. `deferred_live_cancel_drains_at_next_post_turn_boundary_before_follow_up_turn_is_consumed`

现在明确要求：

- 出现 started stdout chunk
- 保留 cancelled tool lineage
- follow-up turn 不会被消费

2. `attached_reconnect_deferred_cancel_drains_at_next_boundary_before_follow_up_turn`

现在明确要求：

- 有 `TurnCompleted(stop_driver = Command)`
- 有 `SessionCancelled`
- 没有 `ToolCallFailed { kind = Cancelled }`
- follow-up turn 不会被消费

3. `dispatch_command_executes_attached_reconnect_deferred_cancel`

现在明确要求：

- runtime command dispatch 最终能把 session 取消掉
- 但不会虚构 cancelled tool failure

这三条放在一起，才真正把 Phase 38 里那条“command/runtime hook/control request/tool orchestration 贯通”的语义差异说清楚。

### `notes/claude-code-best-mainline-plan.md`

把 Phase 38 的竖切片项正式打勾，并把这次结论写回计划：

- live in-flight deferred cancel
- attached reconnect boundary deferred cancel
- runtime command deferred cancel

这三条已经构成一个足够清晰的最小 orchestration consumer chain。

## 为什么这一步重要

很多 runtime 设计在“取消”这件事上会混淆两种完全不同的事实：

1. **当前工具执行被截断**
2. **当前 turn 完成后，边界命令阻止后续继续**

它们最后都可能让 session 变成 `Cancelled`，但 replay 语义完全不同。

如果不把这两类分清：

- trace 会误导
- replay 会误导
- 后续再做 tool batch concurrency 时，cancel lineage 会越补越乱

所以这次先把 deferred-cancel family 的边界事实锁住，比急着长并发调度器更值。

## 一条实用经验

在 orchestration 层里，**“最终同样 cancelled” 不等于 “中间边界相同”**。

最容易犯的错是：

- 看到两个分支最后都 cancelled
- 就把中间事件也写成一样

这通常会把 replay 搞坏。

更稳的做法是：

- 先问这条路径打断的是当前执行体，还是下一步 continuation
- 再决定应该写 tool failure、turn stop，还是 session boundary

这次就是按这个原则把三条 deferred-cancel 入口区分开了。

## 验证

跑过：

```bash
cargo test -p xagents-runtime --lib deferred_live_cancel_drains_at_next_post_turn_boundary_before_follow_up_turn_is_consumed -- --nocapture
cargo test -p xagents-runtime --lib attached_reconnect_deferred_cancel_drains_at_next_boundary_before_follow_up_turn -- --nocapture
cargo test -p xagents-runtime --lib dispatch_command_executes_attached_reconnect_deferred_cancel -- --nocapture
```

后续同提交还会再跑 `cargo test -p xagents-runtime --lib`、`cargo fmt --all --check` 和 `git diff --check`。
