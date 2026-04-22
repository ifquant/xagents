# 背景

前几片已经把事件层和 context 层的 legacy 默认值补了一轮，但 planner contract 自己还有两个关键结构没被单独钉住：

- `PlanControlMetadata`
- `PlanningArtifact`

它们都带了 `#[serde(default)]` 字段。如果未来有人改这些字段，只有上层测试兜底，定位会比较慢。

# 主要目标

补两条 `crates/core` 单测，直接覆盖 planner contract 自身的 legacy 默认值：

- `PlanControlMetadata` 的可选控制字段
- `PlanningArtifact.queue_update_action`

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0311-cover-core-legacy-planner-contract-defaults.md`

新增测试：

- `legacy_plan_control_metadata_defaults_optional_fields()`
- `legacy_planning_artifact_defaults_queue_update_action()`

第一条确认旧版 `PlanControlMetadata` 只有 `kind` 时，其余字段都会回落到安全默认值。

第二条确认旧版 `PlanningArtifact` 缺少 `queue_update_action` 时，会稳定回落到 `None`，同时内层旧版 `decision.control` 也仍为 `None`。

# 关键知识

planner contract 的兼容性和 event 兼容性不是一回事。事件层的 `#[serde(default)]` 只保证外层 tag 能读出来，不代表内层 planner 结构一定还能按旧 JSON 正确反序列化。

也就是说：

- `ExecutionEvent` 测试解决外层壳
- planner contract 测试解决内部 payload

这两层都要有，legacy replay 的防线才闭合。

# 补充知识

对旧数据兼容，`Option<T>` 和布尔字段最容易“看起来没事，实际语义漂移”。一个字段少了，代码不一定 panic，但可能让 planner artifact 被误当成更强语义的新结构。所以这种默认值测试的价值，主要在防“静默误判”，不只是防反序列化报错。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core legacy_plan_control_metadata_defaults_optional_fields
cargo test -p xagents-core legacy_planning_artifact_defaults_queue_update_action
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 `session` replay，也没有补 CLI / protocol 的额外断言；只把 planner contract 自身的 core 级 legacy 默认值契约补齐。
