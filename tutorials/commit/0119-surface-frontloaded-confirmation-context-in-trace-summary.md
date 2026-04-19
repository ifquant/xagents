## 背景

上一轮已经把 low-budget frontloaded 的 resumed confirmation artifact 收口到了更完整的 typed 协议：

- `PlanControlMetadata.confirmation_source`
- `PlanControlMetadata.status_answer_count`

但 session summary 这边还留着一个明显缺口：

- `PlanningTraceSummary` 的 `resume_confirmation_source`
- `PlanningTraceSummary` 的 `status_answer_count`

主要还是靠：

- `TaskQueueRecorded.resume_provenance`
- `StatusAnswerRecorded`

来补齐。

这意味着如果一条 trace 只有 frontloaded resumed confirmation decision，而没有额外的 resume provenance 或 status-answer merge，summary 看到的信息仍然会偏弱。

## 主要目标

把 frontloaded confirmation 的 typed control metadata 真正推进到 trace summary 主路径：

1. `PlannerDecisionRecorded.decision.control.confirmation_source` 进入 summary
2. `PlannerDecisionRecorded.decision.control.status_answer_count` 进入 summary
3. 让 frontloaded resumed confirmation trace 不必再依赖额外 merge 事件才能显出完整上下文

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - `PlanningTraceSummary::apply_event(...)` 现在在处理 `PlannerDecisionRecorded` 时：
    - 如果 summary 里还没有 `resume_confirmation_source`，会优先从 `decision.control.confirmation_source` 填充
    - 会把 `decision.control.status_answer_count` 纳入 summary，并与已有值取更强的一边
  - 保留现有的 resume provenance 和 `StatusAnswerRecorded` 路径，不做破坏式替换
- 补了一条 session 测试：
  - 只靠 frontloaded resumed confirmation 的 `PlanControlMetadata`
  - 也能让 `PlanningTraceSummary` 得到：
    - `plan_control_kind`
    - `resume_confirmation_source`
    - `status_answer_count`
    - `planner_rounds_consumed`
- 在 `README.md` 中：
  - 同步说明 frontloaded confirmation context 已经进入 trace summary 主路径

## 关键知识

### 1. trace summary 不该只会看“结果事件”，也要会看“控制事件”

像 `TaskQueueRecorded`、`StatusAnswerRecorded` 这种事件当然重要，但它们更偏执行后果。

`PlannerDecisionRecorded.decision.control` 记录的是：

- planner 当时到底是怎么理解这条控制路径的

如果 summary 只吃执行结果、不吃控制语义，就会出现一种偏差：

- frontloaded path 明明在 planner 决策里已经有完整上下文
- summary 却要等后续 merge 事件才显得“像样”

这会让前置型路径看起来天然更弱。

### 2. `status_answer_count` 适合做“更强者优先”的汇总

summary 里 `status_answer_count` 不是简单覆盖，而是取更强的一边。

原因是它可能同时来自：

- control metadata
- `StatusAnswerRecorded`

如果后者已经累加得更多，就不该被前者覆盖回更小值；反过来，如果 trace 还没来得及出现 merge 事件，control metadata 也应该先把这条上下文补出来。

## 补充知识

### 1. `resume_confirmation_source` 在 summary 层应优先保留最早的 typed 解释

这次实现里是：

- 只有 summary 里还没 source 时
- 才从 `decision.control.confirmation_source` 填进去

这样做的原因是 summary 的这个字段本来就更偏“这条 trace 的主导 confirmation source”，不是每碰到一个控制事件就反复覆盖。

### 2. 这一步会让 query/aggregate 的 frontloaded resumed confirmation 更可信

因为 `trace-search` 和 aggregate 本来就已经消费 `PlanningTraceSummary`：

- `resume_confirmation_source`
- `status_answer_count`

所以只要 summary 变强，这些上层分析面就能自动受益，不必每层都再单独读 `PlanControlMetadata`。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test
```

重点验证：

- frontloaded resumed confirmation 的 control metadata 进入 `PlanningTraceSummary`
- `resume_confirmation_source` 不再只依赖 provenance
- `status_answer_count` 不再只依赖 `StatusAnswerRecorded`

## 未覆盖项

- 这次还没有为 frontloaded confirmation 增加新的 query 字段或 aggregate 维度
- 也没有改 runtime/planner 的行为策略，本轮只增强 trace summary 的上下文恢复
- 当前重点是先让 summary 面不再弱于 planner 已经拥有的 typed control metadata
