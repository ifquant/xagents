# 背景

前面已经在 `session` 层补了旧版 `CoordinatorObservationRecorded -> ResumedInput` 的 replay 覆盖，但那一层关注的是“恢复后的 trace 和 summary 是否稳定”。要把兼容性契约钉死，还需要在 `core` 直接验证事件本身的 serde 默认值。

否则有人未来改动 `ExecutionEvent::CoordinatorObservationRecorded` 或 `PlannerObservation::ResumedInput` 的默认字段时，问题只能靠更高层 replay 测试间接发现。

# 主要目标

补一条 `crates/core` 单测，直接覆盖旧版 `CoordinatorObservationRecorded` 在以下情况下的默认回落：

- 事件级缺少 `non_consuming_resumed`
- 内层 `ResumedInput` 缺少 typed resumed fields

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0309-cover-core-legacy-coordinator-observation-defaults.md`

新增测试 `legacy_coordinator_observation_recorded_defaults_resumed_metadata()`，它直接反序列化一条旧事件 JSON，并断言：

- `non_consuming_resumed == false`
- `status_answer_count == 0`
- history vectors 都是空
- `dominant_resume_confirmation_pattern == None`
- `dominant_resume_stop_reason == None`
- `resumed_append_state == ResumedAppendState::None`

# 关键知识

这里是在补“事件壳”和“观察负载”两层默认值的联动契约：

- 外层 `ExecutionEvent::CoordinatorObservationRecorded`
- 内层 `PlannerObservation::ResumedInput`

两层任意一层少了 `#[serde(default)]`，旧日志恢复就可能失败，或者恢复出错误的默认语义。

# 补充知识

兼容性测试最好尽量贴近真实旧 JSON，而不是只构造新结构体再删字段。原因很简单：历史文件里真正会出现的是 enum tag、嵌套对象和缺字段的组合，而不是理想化的 API 调用。

另外，把这种测试写在 `core`，能让失败位置更靠近协议源头。这样回归时更容易判断是 serde 契约断了，还是上层 replay / summary 逻辑断了。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core legacy_coordinator_observation_recorded_defaults_resumed_metadata
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 `session` replay，也没有加 CLI / protocol 层的额外断言；只把 `CoordinatorObservationRecorded` 的 core 级 legacy 默认值契约补齐。
