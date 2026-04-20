# 0137 Expose Resume Stop Reason In Trace

上一轮我们已经把 repeated append 本身推进成了独立的 `Stop` 阈值：

- 不再要求 low-budget
- 只要 `ResumedResumeConfirmationFollowUp` 已经 append 到 `Multiple`
- 后续弱确认就会直接收口成 `Stop`

但 trace/replay 还有一个很实际的问题：

- 你能看到 `queue_update_action = Stop`
- 也能看到 `plan_control_kind`
- 可还是要靠 follow-up goal 文本去猜，这次 stop 到底是：
  - history-based confirmation 本来就该 stop
  - 还是 repeated append 触发的 stop

这轮就是把这个猜测空间收掉。

## 1. 新增 typed `resume_stop_reason`

这次加了一个很窄的 typed 字段：

```rust
enum ResumeStopReason {
    HistoryBasedConfirmation,
    RepeatedContinuationPreservingConfirmation,
}
```

它会同时进入两层协议：

- `PlanControlMetadata.resume_stop_reason`
- `ExecutionEvent::TaskQueueRecorded.resume_stop_reason`

这样 stop 的来源不再只是 planner 层内部知识，也不再只是 follow-up goal 里的一句自然语言。

## 2. 为什么挂两层

只挂在 `PlanControlMetadata` 还不够，因为 replay 更常直接看事件流。

只挂在 `TaskQueueRecorded` 也不够，因为 stop 来源本身首先是 planner control 语义。

所以现在是：

- planner 先在 control metadata 里显式声明 stop 来源
- runtime 在落 `TaskQueueRecorded` 时把这条 typed reason 带下来

这样 source of truth 和 trace event 就保持一致。

## 3. 这轮先做到哪里

这一轮先把它推进到了 protocol 和 trace detail：

- repeated append stop 会写成 `RepeatedContinuationPreservingConfirmation`
- history-based confirmation stop 会写成 `HistoryBasedConfirmation`
- `session trace` 的 node summary 会直接打印 `resume_stop_reason=...`

也就是说，现在 replay 时已经不需要再从：

- `queue_update_action = Stop`
- `plan_control_kind = ...`
- `goal = finish ...`

这几条信号手工拼推断链了。

## 4. 为什么这轮不继续硬塞进 query

如果这轮直接把 `resume_stop_reason` 全面推进到 summary/query/filter/group-by，代价不在行为，而在测试面：

- `PlanningTraceSummary`
- `PlanningTraceQuery`
- 一大批现有 session tests 的 struct literals

都会被新字段拖着一起改。

这不是做不到，而是这一刀的最高性价比还没到那一步。

所以这次先做：

- typed protocol
- runtime event propagation
- trace detail visibility

把“别再靠文案猜”这个核心问题先解决。

## 5. 验证

这轮补的关键验证点是：

1. `planning_trace_nodes_expose_resumed_append_queue_nodes`
   - 现在不只检查 `ResumeAppendPlan`
   - 还直接检查 node summary 里出现
     `resume_stop_reason=Some(RepeatedContinuationPreservingConfirmation)`

另外也重新跑了：

```bash
cargo fmt
cargo test -p xagents-core --lib
cargo test -p xagents-session --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test
```

## 6. 下一步

下一步如果继续推进，最自然的就是把 `resume_stop_reason` 再正式拉进：

- `PlanningTraceSummary`
- `trace-search` filter / aggregate / group-by

到那时就不只是 trace detail 可见，而是 cross-session query 也能直接区分：

- 多少 stop 是 history-based confirmation
- 多少 stop 是 repeated append 触发的收口
