# 背景

上一轮已经把 planner / critic 的 binding 从 worker model 里拆出来了：

- `planner_brain_binding`
- `critic_brain_binding`

这让 profile 可以明确声明“控制面该用谁”。  
但运行时还有一个明显问题：

- planner 仍然默认继承 `timeout_secs`
- critic 仍然默认继承 `timeout_secs`
- 控制面也没有自己独立的最小 budget 语义

这意味着虽然装配层已经分离，**执行约束** 还没有分离。

# 主要目标

这次提交做的是把 control plane 的执行约束也独立出来：

- planner 有自己的 timeout
- critic 有自己的 timeout
- planner 有自己的最小 round budget
- critic 有自己的 review budget

这样 profile 才真正能描述：

- worker path 怎么跑
- control path 怎么跑

# 改动概览

## 1. `AgentProfile` 新增 `control_plane_policy`

改动文件：

- `crates/core/src/lib.rs`

新增：

- `ControlPlanePolicy`

字段包括：

- `planner_timeout_secs`
- `critic_timeout_secs`
- `max_planner_rounds`
- `max_critic_reviews`

`AgentProfile` 现在通过：

- `control_plane_policy`

持有这组配置，并且用 `serde(default)` 保持旧 profile 兼容。

默认策略是：

- `coding-default`：planner/critic timeout 都是 5 秒，planner rounds 12，critic reviews 2
- `domain-blank`：critic review budget 直接是 0

## 2. planner route 现在有独立 timeout 和 round budget

改动文件：

- `crates/runtime/src/lib.rs`

新增 helper：

- `route_request_with_policy(...)`

它负责做两件事：

1. 检查 `max_planner_rounds`
2. 用 `planner_timeout_secs` 包裹 planner 调用

一旦 planner budget 用完，runtime 就不会再继续把当前观察交给 planner。  
如果 planner 超时，也会回落到现有 fallback 路径，而不是无限等。

## 3. critic review 现在有独立 timeout 和 review budget

这次把 critic 相关路径也拉出来了：

- critic 执行使用 `critic_timeout_secs`
- critic spawn 前会检查 `max_critic_reviews`

如果 critic review budget 已经耗尽：

- runtime 不再继续 spawn critic
- 而是回落到现有的 planner fallback / review fallback 路径

这让 `CriticReviewMode::Always` 也不再意味着“无上限地继续派 critic”。

## 4. planner / critic 计数会跨 resume 延续

为了让这组 policy 不只在“新 session 的单次运行里”生效，这次还加了历史计数恢复：

- planner rounds 从已有 `PlannerDecisionRecorded` 估算
- critic reviews 从已有 `TurnStarted { actor: Critic }` 估算

这样 resumed session 继续执行时，不会把 control plane budget 当作全新开始。

## 5. profile JSON 和测试一起同步

改动文件：

- `profiles/coding-default.json`
- `profiles/domain-blank.json`
- `crates/runtime/src/lib.rs`

新增了三类针对性测试：

- `planner_timeout_policy_skips_slow_planner_route`
- `critic_timeout_policy_uses_control_plane_timeout`
- `max_critic_reviews_policy_forces_review_fallback_path`

它们分别证明：

- planner timeout 真会改行为
- critic timeout 真会改行为
- critic review budget 真会改变是否 spawn critic

# 为什么这一步重要

因为“能独立装配 binding”和“能独立控制执行约束”是两件不同的事。

如果只拆 binding，不拆 timeout/budget：

- planner 还是会和 worker 一起受同一套限制
- critic 还是会和 worker 一起受同一套限制

那控制面就只是“换了 provider”，但并没有真正成为一层独立运行时能力。

这次之后，planner/critic 才开始更像真正的 control plane。

# 补充知识

## 补充 1：控制面 budget 和 worker budget 不应该完全混用

worker budget 更多是在限制：

- tool 调用数量
- 多步执行深度

但 planner / critic 的风险更接近：

- 思考时间过长
- 重规划次数过多
- review 无限循环

所以给它们独立的最小 budget 语义，通常比继续硬塞进 worker budget 更合理。

## 补充 2：resume 语义里，budget 也属于状态的一部分

很多人做 resume 时只记：

- 输出
- queue
- memory

但如果执行约束会跨轮继续生效，那么：

- planner 已经用了多少次
- critic 已经跑了多少次

其实也属于 runtime 状态的一部分。

这次虽然只是先用事件流做恢复估算，但方向是对的。

# 验证

这次实际跑了：

```bash
cargo fmt
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test
```

# 未覆盖项

这次还没有做：

- 没有把 planner / critic 的 remaining budget 显式写进 `PlannerContextPacket`
- 没有把 control plane policy 细分到 delegation / review subtype 级别
- 没有给 planner / critic 单独加 event 级预算消耗记录
