# 0304 覆盖旧 PlannerDecisionRecorded 事件 replay

## 背景

`PlannerDecisionRecorded` 这条事件后来演进了两块可选信息：

- 事件级 `non_consuming_resumed`
- `PlanDecision.control` / `PlanningArtifact.queue_update_action`

老事件日志里，这些字段可能都不存在。core 层已经通过 `serde(default)` 允许类型级回落，但 session 的真实兼容边界仍是 JSONL replay 和 trace summary。

## 本次修改

- 新增 `resume_accepts_legacy_planner_decision_without_control_metadata`。
- 测试直接写入旧格式 `PlannerDecisionRecorded` JSONL 事件：
  - 缺少 `non_consuming_resumed`
  - `decision` 没有 `control`
  - `planning_artifact` 没有 `queue_update_action`
- 断言 `resume(...)` 后：
  - 这些字段都回落到默认值
  - trace 节点描述显示 `control=none`
  - trace summary 仍能正确统计 path 和 consumed planner round

## 设计原则

planner 事件是 trace summary 的主数据源。只要旧事件还可能存在，`PlanDecision` 的新控制元数据就不能成为 replay 的硬前置条件。

这次只补兼容测试，不改变 planner/runtime/session 逻辑。

## 验证

```bash
cargo test -p xagents-session resume_accepts_legacy_planner_decision_without_control_metadata
cargo test -p xagents-session --lib
```
