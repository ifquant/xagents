# 0282 覆盖 validation failure 的 replanning metadata

## 背景

0279 给 `ToolFailureObservation` 增加了 `tool_name` 和 `error_kind`。当时主要覆盖了普通 shell 执行失败，也就是 `ExecutionFailed`。

前几轮还收紧了 malformed tool call：

- `shell:` 会变成空 command validation error。
- `search:needle` / `search:needle:` 会保留空 path，交给 executor validation。

这些 validation failure 也应该在 control-path replanning packet 里保留 typed `error_kind`，不能退回只看错误字符串。

## 本次修改

- `ReplanningTestRouter` 增加 validation failure 测试分支。
- 新增 runtime 测试 `tool_validation_failure_preserves_typed_error_kind_in_replanning`。
- 测试通过 `shell:` 触发真实 executor validation failure。
- 断言 planner context 里的 `PlannerObservation::ToolFailure` 包含：
  - `tool_name == "shell"`
  - `error_kind == Validation`

## 边界说明

timeout 仍然走专门的 `TimeoutObservation` replanning path。也就是说，timeout 恢复不强制再产生一次 `ToolFailureObservation` planner decision；否则会让同一个失败同时消耗两条 control-path planning。

## 验证

```bash
cargo test -p xagents-runtime tool_validation_failure_preserves_typed_error_kind_in_replanning
cargo test -p xagents-runtime tool_failure_can_trigger_replanning_when_critic_is_disabled
cargo test -p xagents-runtime tool_timeout_can_trigger_replanning_when_critic_is_disabled
```
