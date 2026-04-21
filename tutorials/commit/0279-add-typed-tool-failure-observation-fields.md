# 0279 给 tool failure observation 增加 typed 字段

## 背景

前几轮把 tools executor 的 validation 边界收紧了：缺失字段、空 path、空 shell command 都会返回 validation error。继续检查 runtime 失败链路时，发现 `ToolCallFailed` 事件已经保留了 `ToolErrorKind`，但传给 planner 的 `ToolFailureObservation` 只包含：

- `failure_kind`
- `error_message`

这会让 planner 或 trace 展示想区分 `Validation`、`ExecutionFailed`、`Timeout` 时只能解析字符串。

## 本次修改

- `ToolFailureObservation` 新增 optional typed 字段：
  - `tool_name: Option<String>`
  - `error_kind: Option<ToolErrorKind>`
- 两个字段都带 `#[serde(default)]`，旧 JSON 反序列化时默认为 `None`。
- runtime tool failure replanning observation 会填入工具名和错误类型。
- session trace context 输出补充 `tool=` 和 `error_kind=`。
- 更新 core/runtime/brains 测试样例。

## 兼容性

这是向后兼容的 schema 扩展：

- 新事件会带 typed 字段。
- 旧事件缺字段仍能解析。
- 现有 planner 行为不变，只是可消费的信息更完整。

## 验证

```bash
cargo test -p xagents-core tool_failure_observation_round_trips
cargo test -p xagents-core legacy_tool_failure_observation_defaults_typed_fields
cargo test -p xagents-runtime tool_failure_can_trigger_replanning_when_critic_is_disabled
cargo test -p xagents-brains planner_route_understands_structured_tool_failure_observation
```
