# 0292 覆盖 legacy ResumedInput observation 默认值

## 背景

`PlannerObservation::ResumedInput` 后续增加了多组 typed resumed signal：

- `status_answer_count`
- `resume_provenance_history`
- `resume_confirmation_source_history`
- `plan_control_kind_history`
- `dominant_resume_confirmation_pattern`
- `dominant_resume_stop_reason`
- `resumed_append_state`

这些字段都带 `serde(default)`，旧事件里缺字段时应当能继续反序列化。但之前主要通过 `PlannerContextPacket` 的 legacy 包装样例间接覆盖，还没有直接覆盖 `PlannerObservation::ResumedInput` 自身。

## 本次修改

- 增加 `legacy_resumed_input_observation_defaults_typed_fields`。
- 构造只包含老三字段的 `ResumedInput` JSON：
  - `memory_present`
  - `active_event_count`
  - `prior_turns_completed`
- 断言新增 typed 字段会落到空 history / `None` / `ResumedAppendState::None`。

## 设计原则

协议层兼容性应该在字段所属类型上直接测试。这样以后如果有人改动 `PlannerContextPacket` 测试，也不会意外丢掉 `PlannerObservation::ResumedInput` 的 legacy fallback 保障。

## 验证

```bash
cargo test -p xagents-core legacy_resumed_input_observation_defaults_typed_fields
cargo test -p xagents-core --lib
```
