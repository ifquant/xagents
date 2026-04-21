# 0283 覆盖 critic timeout fallback 边界

## 背景

runtime 里有几类 timeout：

- planner timeout：planner route 超时后不产出 artifact
- tool timeout：进入 `TimeoutObservation` control-path replanning
- brain/model timeout：进入 `TimeoutObservation` control-path replanning
- critic timeout：生成 fallback critique 文本

前几轮补 typed failure metadata 时，容易把这些 timeout 都混成同一种 control observation。实际策略不是这样：critic 是辅助审查，不应该因为 critic provider 超时再触发一条新的 timeout replanning 链。

## 本次修改

- 扩展 `critic_timeout_policy_uses_control_plane_timeout` 测试。
- 断言 critic timeout 会落成 fallback critique 文本。
- 断言事件流里不会出现 `TimeoutObservation { timeout_kind: "critic" }`。

## 设计原则

critic timeout 是审查能力失败，不是任务执行路径本身失败。当前策略是降级成 fallback critique，让后续 control path 继续推进，而不是再开启一轮 timeout recovery。

这和 tool timeout 不同：tool timeout 表示实际执行路径被卡住，所以需要 `TimeoutObservation` 交给 planner 决定是否恢复。

## 验证

```bash
cargo test -p xagents-runtime critic_timeout_policy_uses_control_plane_timeout
```
