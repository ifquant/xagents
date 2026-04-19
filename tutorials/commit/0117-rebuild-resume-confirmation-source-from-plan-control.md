## 背景

前一轮已经把 `plan_control_kind_history` 推进到了：

- planner 的弱 resumed confirmation fallback
- runtime 的 direct-resume confirmation 判定

但恢复包里还有一个剩余缺口：

- `resume_confirmation_source_history` 主要还是靠 provenance 回放
- `PlanControlMetadata.confirmation_source` 和 `PlanControlKind` 本身虽然已经存在，却没有系统性地反哺 session memory

这意味着某些 trace 即使已经有明确的 typed control metadata，resume memory 里的 source history 也可能比实际控制流更弱。

## 主要目标

把 resumed confirmation source 的重建也 typed 化：

1. `PlannerDecisionRecorded.decision.control` 能直接累计进 `resume_confirmation_source_history`
2. `QueueUpdateAction::Resume` 在 provenance 没给出 source 时，也能回退到最近的 typed planner control source
3. 恢复包里的 source history 不再只依赖 provenance 事件链

## 改动概览

- 在 `crates/runtime/src/lib.rs` 中：
  - 新增 `resume_confirmation_source_from_plan_control(...)`
  - 优先读取 `PlanControlMetadata.confirmation_source`
  - 如果 metadata 里没显式写 source，就按 kind 推断：
    - `ResumedHistoryConfirmationFollowUp -> HistoryBased`
    - `ResumedLowBudgetConfirmationFollowUp` / `ResumedResumeConfirmationFollowUp -> LowBudget`
  - session memory 回放 `PlannerDecisionRecorded` 时：
    - 会继续累计 `plan_control_kind_history`
    - 同时也会把 derived source 累计进 `resume_confirmation_source_history`
  - `TaskQueueRecorded { queue_update_action: Resume }` 如果没有 provenance source：
    - 会回退到最近一次 planner control 里已经推断出的 source
    - 从而补上 `active_queue_resume_confirmation_source`
- 补了两条 runtime 单测：
  - 只靠 plan control metadata，也能重建 `resume_confirmation_source_history`
  - 如果 metadata 显式给了 `confirmation_source`，runtime 会优先信这条强类型字段，而不是再从 kind 反推
- 在 `README.md` 中：
  - 同步说明 resume memory 现在也会从 typed control metadata 重建 confirmation source

## 关键知识

### 1. provenance 是结果，control metadata 更接近原因

`ResumeProvenance` 更像是“这次 resume 最终被归类成了什么”。

而 `PlanControlMetadata` 更接近 planner 当时的控制意图：

- 是哪类 control path
- 这条 path 是否 frontloaded
- 对 resumed confirmation 来说，它到底来自哪种 source

所以如果只从 provenance 倒推 source，memory 会天然更脆。把 control metadata 也纳入回放，恢复包的解释力才更稳定。

### 2. 恢复包里的“当前 source”和“历史 source”应该一起变强

这次不是只修 `resume_confirmation_source_history` 计数，还顺手补了：

- `active_queue_resume_confirmation_source`

否则会出现一种尴尬状态：

- 历史 summary 已经知道这是 `HistoryBased`
- 但 active queue 自己还显示 `None`

这样 resumed planner prompt 和 direct-resume heuristic 读到的上下文就会不对齐。

## 补充知识

### 1. 显式 metadata 要优先于 enum-kind 推断

这次专门补了一条测试，锁住一个原则：

- 如果 `PlanControlMetadata.confirmation_source` 已经显式存在
- runtime 就应该优先相信这条字段
- 而不是再从 `PlanControlKind` 猜一遍

这是协议层常见的优先级规则：显式字段比约定推断更强。

### 2. 从 kind 推 source 时，`ResumedResumeConfirmationFollowUp` 仍然归到 `LowBudget`

这不是名字问题，而是现有恢复链定义的一部分。

在当前语义里，这个 kind 仍然属于 low-budget confirmation 链的延续，不该被误归到 history-based。

所以这里的 fallback 不是重新设计 source taxonomy，而是让 memory reconstruction 与现有 planner/runtime policy 保持一致。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test
```

重点验证：

- session memory 从 `PlanControlMetadata` 重建 `resume_confirmation_source_history`
- `active_queue_resume_confirmation_source` 在缺少 provenance source 时的 fallback
- metadata 显式 `confirmation_source` 优先于 kind 推断

## 未覆盖项

- 这次还没有把 `resume_confirmation_source_history` 的 typed reconstruction 继续推到 query/aggregate 的新维度
- 也没有改 planner 的 source taxonomy，本轮只是让 memory reconstruction 和现有 policy 对齐
- 当前重点是先让 resume memory 的 source 语义不再弱于 planner/runtime 已经掌握的 typed control metadata
