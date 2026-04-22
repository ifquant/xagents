# 0301 覆盖旧 ToolFailureObservation 事件 replay

## 背景

`ToolFailureObservation` 后来增加了两个 typed 字段：

- `tool_name`
- `error_kind`

core 层已经保证旧 JSON 缺少这两个字段时会默认成 `None`。但 session 的真实兼容边界是 JSONL event replay：旧状态文件会先被读取成 `ExecutionEvent::CoordinatorObservationRecorded`，再被 trace/detail 逻辑消费。

## 本次修改

- 新增 `resume_accepts_legacy_tool_failure_observation_without_typed_fields`。
- 测试直接写入旧格式 `CoordinatorObservationRecorded` JSONL 事件，其中 `ToolFailure` 不包含 `tool_name` 和 `error_kind`。
- 断言 `resume(...)` 能恢复该事件，typed 字段默认为 `None`，并且 planner observation 描述仍能生成。

## 设计原则

旧事件日志兼容要覆盖到真正的 replay 路径。只测 `ToolFailureObservation` 自身的反序列化还不够，因为 session/trace 层会继续消费这些字段并格式化输出。

这次只补 replay 测试，不改变 runtime、planner 或 trace 行为。

## 验证

```bash
cargo test -p xagents-session resume_accepts_legacy_tool_failure_observation_without_typed_fields
cargo test -p xagents-session --lib
```
