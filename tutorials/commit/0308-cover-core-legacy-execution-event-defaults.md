# 背景

前几片已经在 `crates/session` 把旧 JSONL replay 路径补了一轮，但那一层测到的是“文件恢复后行为是否稳定”。如果要把兼容性边界钉死，还需要在 `crates/core` 直接验证 `ExecutionEvent` 自己的 serde 默认值。

否则未来有人改 `ExecutionEvent` 字段或 serde 标记时，`session` 侧可能要等到 replay 测试才会报警，定位会更慢。

# 主要目标

补两条 `core` 单测，直接覆盖旧版事件缺字段时的默认回落：

- `PlannerDecisionRecorded.non_consuming_resumed`
- `TaskQueueRecorded` 的 resumed metadata

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0308-cover-core-legacy-execution-event-defaults.md`

新增测试：

- `legacy_planner_decision_recorded_defaults_non_consuming_resumed_to_false()`
- `legacy_task_queue_recorded_defaults_resume_metadata()`

第一条确认旧版 `PlannerDecisionRecorded` 缺少 `non_consuming_resumed` 时，会默认成 `false`，并且旧版 `decision.control` / `planning_artifact.queue_update_action` 仍回落到 `None`。

第二条确认旧版 `TaskQueueRecorded` 缺少：

- `resume_provenance`
- `resume_confirmation_source`
- `plan_control_kind`
- `resume_stop_reason`

时，都会稳定默认成 `None`。

# 关键知识

`session` replay 测试和 `core` serde 测试关注点不一样：

- `core` 测的是“结构体反序列化契约”
- `session` 测的是“恢复后的行为和统计结果”

这两层都要有，兼容性防线才完整。只测 replay，不足以快速定位是 serde 断了还是 summary 逻辑断了；只测 core，也不足以保证恢复后的 trace/query 不跑偏。

# 补充知识

对 legacy 兼容字段，最常见也最容易被回归破坏的就是布尔和 `Option<T>`：

- 布尔少字段时要确认是不是安全默认值
- `Option<T>` 少字段时要确认不会被误填成某个业务含义

这类测试写在类型定义附近，维护成本很低，但对防回归很有效。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core legacy_planner_decision_recorded_defaults_non_consuming_resumed_to_false
cargo test -p xagents-core legacy_task_queue_recorded_defaults_resume_metadata
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 `session` replay，也没有补 CLI / protocol 层的额外断言；只把 `ExecutionEvent` 本身的 legacy 默认值契约补齐。
