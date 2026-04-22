# 0303 覆盖旧 ResumedInput 事件 replay

## 背景

`PlannerObservation::ResumedInput` 后来增加了一组 typed resumed 字段：

- `status_answer_count`
- provenance / confirmation / control history
- `dominant_resume_confirmation_pattern`
- `dominant_resume_stop_reason`
- `resumed_append_state`

同时，包裹它的 `CoordinatorObservationRecorded` 事件也增加了 `non_consuming_resumed`。

core 层已经给这些字段加了 legacy fallback，但如果不走真实 JSONL replay，一旦 session trace 恢复或展示逻辑未来调整，兼容仍可能被破坏。

## 本次修改

- 新增 `resume_accepts_legacy_resumed_input_observation_without_typed_fields`。
- 测试直接写入旧格式 `CoordinatorObservationRecorded` JSONL 事件：
  - 缺少 `non_consuming_resumed`
  - 内部 `ResumedInput` 只保留早期基础字段
- 断言 `resume(...)` 后：
  - 所有新增 typed resumed 字段都回落到默认值
  - planner observation 描述仍显示 `0/none`
  - trace summary 仍保持 `non_consuming_resumed_count == 0`

## 设计原则

旧 resumed 事件兼容不只是“能反序列化”。更关键的是 trace summary 和 trace detail 不能因为新增 typed signal 缺失而产生错误计数或异常展示。

这次只补 replay 测试，不改变 session、runtime 或 planner 行为。

## 验证

```bash
cargo test -p xagents-session resume_accepts_legacy_resumed_input_observation_without_typed_fields
cargo test -p xagents-session --lib
```
