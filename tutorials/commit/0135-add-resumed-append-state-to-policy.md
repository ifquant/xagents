# 0135 Add Resumed Append State To Policy

这一提交把 `resumed append` 从“只能在 query 里观察”推进到了“planner/runtime 会直接消费”的 control-plane 信号。

前一轮已经能在 `trace-search` 里看见：

- `resumed_append_count`
- `resumed_append_state`
- `resume_confirmation_source + resumed_append_state`

但这些都还停留在分析面。系统能回答“哪类恢复确认更常 append 多次”，却还不会因为这条模式已经反复出现，就主动调整后续 continuation 策略。

## 这次改了什么

核心改动在：

- `crates/core/src/lib.rs`
- `crates/runtime/src/lib.rs`
- `crates/brains/src/lib.rs`

### 1. 把 `resumed_append_state` 提升成协议字段

`core` 新增了强类型枚举：

```rust
enum ResumedAppendState {
    None,
    Single,
    Multiple,
}
```

它现在会直接进入：

- `SessionMemoryPacket`
- `PlannerObservation::ResumedInput`
- `PlannerContextPacket`

这样 resumed continuation 的 append pattern 不再只存在于 session query summary，而是进入了 runtime 和 planner 的正式输入面。

### 2. runtime 从事件流重建 `resumed_append_state`

`session_memory_packet(...)` 现在会统计恢复确认相关的 `TaskQueueRecorded { queue_update_action: Append }` 次数，但只计算真正属于 resumed confirmation control path 的 append：

- `ResumedResumeConfirmationFollowUp`
- `ResumedLowBudgetConfirmationFollowUp`
- `ResumedHistoryConfirmationFollowUp`

然后把计数折算成：

- `None`
- `Single`
- `Multiple`

并写入 `SessionMemoryPacket.resumed_append_state`。

这一步很关键，因为后续 resumed session 不该再依赖 trace-search 或外部分析才能知道“这条链已经 append 过很多次”。

### 3. planner 开始直接消费这条 append pattern

`brains` 在处理 resumed weak confirmation 时，原本 low-budget + dominant `ResumedResumeConfirmationFollowUp` 会继续 frontload 成：

- `follow_up_goal = finish the resumed confirmation flow while preserving continuation context`
- `queue_update_action = Append`

现在多加了一条收紧规则：

- 如果 `resumed_append_state == Multiple`
- 并且 dominant low-budget control kind 仍然是 `ResumedResumeConfirmationFollowUp`

那么后续弱确认会被 frontload 成：

- 更明确的停止型 follow-up goal
- `queue_update_action = Stop`

也就是说，系统会在“已经反复 append 过”的情况下，优先结束这条 continuation-preserving confirm 链，而不是继续把 active queue 往后接长。

## 为什么这样做

`Append` 型 resumed confirmation 的价值，在于保留 continuation context。

但如果已经多次 append，再继续对弱确认词一律做 `Append`，队列语义就会越来越像“无边界续写”，而不是“保守地继续已有上下文”。`Multiple` 在这里就是一个很自然的收口信号：

- `None` / `Single`：说明还在建立或延续 continuation context，继续 `Append` 是合理的
- `Multiple`：说明这条 continuation-preserving confirm 已经成立过多次，再继续追加的收益开始下降，应该优先考虑停止式收尾

这就是这次 policy 收紧的理由。

### 4. runtime 的 direct-resume 启发式也同步收紧

如果只改 planner，而不改 runtime 的 resumed confirmation shortcut，会留下一个很实际的问题：

- planner 知道 `multiple append` 之后该收口
- 但 runtime 仍可能把 `ok` / `好的` / `行` 这类弱确认直接解释成 `Resume`
- 这样就会在真正进入 planner 之前把这条 stop 策略绕过去

所以这次还同步改了 `request_prefers_status_answer_resume_confirmation(...)`：

- 强确认词如 `go ahead`、`continue then` 仍然允许 direct resume
- 弱确认词只有在 `resumed_append_state != Multiple` 时，才允许 direct resume
- 一旦已经进入 `Multiple`，弱确认词会主动退回 planner route

这一步的作用不是让 runtime 自己决定 stop，而是把 stop/finish 的决定权交还给 planner，从而让上一节的 planner policy 真正有机会执行。

## 测试

这次补了三类验证：

1. `core`
   - round-trip 继续通过，说明新字段不会破坏协议兼容

2. `runtime`
   - `session_memory_packet_reconstructs_resumed_append_state`
   - `planner_frontloaded_repeated_resume_confirmation_stops_after_multiple_appends`
   - `repeated_resumed_append_weak_confirmation_uses_planner_instead_of_direct_resume`

3. `brains`
   - `planner_route_stops_repeated_resumed_append_confirmations`

最终跑了：

```bash
cargo fmt
cargo test -p xagents-core --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test
```

全部通过。
