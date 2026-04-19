## 背景

前一轮已经把恢复态里“看完状态后再说一句 `go ahead`”收口成了 direct resume 行为。  
但 trace/replay 侧还有一个缺口：

- 你能看见 `QueueUpdateAction::Resume`
- 但你看不出它到底是哪一种恢复

这会让下面几种情况在回放里混成一团：

- 用户明确说 `continue`
- low-budget preplanned wrap-up
- 看完 `status-check` 之后再确认继续

如果以后要审计恢复策略，或者比较不同 continuation heuristic 的命中率，只靠 `reason` 文本是不稳的。

## 主要目标

把 resumed queue continuation 的来源收成强类型 `ResumeProvenance`，并贯穿：

1. `TaskQueueRecorded`
2. `SessionMemoryPacket`
3. trace node summary
4. resumed planner prompt 的 `active_queue_memory`

这样 replay 和 resume 都能直接看见“这条 queue 为什么会被恢复”。

## 改动概览

- 在 `crates/core/src/lib.rs` 里新增了 `ResumeProvenance`
  - `ExplicitContinue`
  - `LowBudgetPreplannedWrapUp`
  - `LowBudgetStatusFollowUpConfirmation`
- `ExecutionEvent::TaskQueueRecorded` 现在新增 `resume_provenance`
- `SessionMemoryPacket` 现在新增 `active_queue_resume_provenance`
- `crates/runtime/src/lib.rs` 在 direct resume 分支里会按恢复来源填这条 provenance
- runtime 的 memory 重建也会从 `TaskQueueRecorded` 回放出 provenance
- `crates/session/src/lib.rs` 的 trace summary 和 planner prompt 摘要会直接显示这条 provenance

## 关键知识

### `QueueUpdateAction` 只回答“做了什么”，不回答“为什么这么做”

`Resume` 只能说明 coordinator 选择了“沿用旧 queue”，但不能说明触发条件。

这类情况下最稳的做法通常不是再塞更多布尔字段，而是把“触发来源”独立建成一个小 enum。  
这样之后如果继续新增恢复路径，扩的是 provenance 枚举，而不是不断在事件上堆更多含糊标记。

### provenance 最适合挂在 queue event 和 memory packet 上

这次没有把 provenance 强行加到所有 coordinator 事件上，原因很直接：

- 真正需要 provenance 的对象，是“被恢复的 queue”
- `TaskQueueRecorded` 是这个语义最准确的落盘位置
- `SessionMemoryPacket` 是 resume 时最需要继续带着它走的位置

这样可以保持协议面干净，不会把所有 observe/plan 事件都一起膨胀。

## 补充知识

### trace 可读性最容易败给“只在 reason 里埋语义”

如果只靠：

```text
reason=resume unfinished queue directly from session memory; low_budget_status_resume_confirmation=true
```

那 trace 对机器和人都不够稳定：

- 机器要解析字符串
- 人要先知道有哪些关键词才读得懂

把 provenance 单独落成字段之后，trace summary 就能稳定输出：

```text
action=Resume provenance=Some(LowBudgetStatusFollowUpConfirmation)
```

这比从一长串 `reason` 里猜要可靠得多。

## 验证

执行了以下验证：

```bash
cargo test -p xagents-runtime --lib low_budget_status_follow_up_confirmation_resumes_queue_directly -- --nocapture
cargo test -p xagents-runtime --lib resume_context_carries_queue_aware_memory_packet -- --nocapture
cargo test -p xagents-session --lib planning_trace_nodes_expose_resume_queue_nodes -- --nocapture
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有继续扩 `trace-search` 的过滤维度；目前 provenance 先进入 trace detail 和 memory/prompt 即可
- 这次也没有把 provenance 复制到 `CoordinatorPlanned` 或 `PlannerDecisionRecorded`，因为当前目标是把 provenance 绑定到 queue 恢复本身，而不是放大到所有 planning 事件
