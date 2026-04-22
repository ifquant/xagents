# 背景

前面已经补了 `PlanningArtifact`、`PlanControlMetadata` 和多层 event/context 的 legacy 默认值，但 `PlanDecision` 自己的 `control` 字段还只是被上层测试间接覆盖。

这类“只被高层顺带测到”的字段，未来很容易在重构时被静默回归。

# 主要目标

补一条 `crates/core` 单测，直接锁定旧版 `PlanDecision` 缺少 `control` 时，会稳定回落到 `None`。

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0313-cover-core-legacy-plan-decision-defaults.md`

新增测试 `legacy_plan_decision_defaults_control_metadata()`，它直接反序列化一个旧版 `PlanDecision` JSON，并断言：

- `path`、`instruction`、`reason`、`confidence`、`payload` 正常恢复
- `control == None`

# 关键知识

`PlanDecision` 是 planner payload 的核心节点。很多更高层结构都会嵌它：

- `PlanningArtifact.decision`
- `ExecutionEvent::PlannerDecisionRecorded.decision`

如果只靠这些外层结构顺带覆盖，就很难在回归时第一时间判断问题到底出在：

- `PlanDecision` 本身
- 还是外层结构/事件的 serde 契约

把基础类型单独测掉，定位会更快。

# 补充知识

兼容性测试不一定要覆盖“大对象”。对这种会被多层复用的中间 payload，越底层越值得单独立约。因为一旦它坏了，表面上会在很多地方同时炸，但真正根因只有一个。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core legacy_plan_decision_defaults_control_metadata
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 `session` replay，也没有补 CLI / protocol 的额外断言；只把 `PlanDecision.control` 的 core 级 legacy 默认值契约补齐。
