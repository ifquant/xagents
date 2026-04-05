# 0006 为 profile 增加 sub-agent 生命周期策略

## 背景

在 `xagents` 支持从 `profiles/` 加载 `AgentProfile` 之后，profile 已经能控制工具白名单、brain 绑定、budget 和 timeout，但还不能显式控制“子 agent 是否允许出现、何时出现、最多出现多少个”。

如果这部分还写死在 runtime 里，后续做领域 agent 时就会出现两个问题：

- profile 能决定工具，却不能决定 agent 生命周期
- 子 agent 策略会逐渐被硬编码进 runtime，而不是通过装配层表达

## 主要目标

这次改动的目标是让 profile 可以直接表达子 agent 生命周期策略，包括：

- worker 是否允许派生
- critic 在什么条件下介入
- 一个任务最多可以派生多少个子 agent

## 改动概览

这次新增了 `sub_agent_policy`，包含三个字段：

- `worker_spawn_strategy`
- `critic_review_mode`
- `max_children_per_task`

并完成了这些接线：

- `core`：新增策略类型并挂到 `AgentProfile`
- `profiles/`：为现有 profile 写入显式策略
- `runtime`：
  - 在 worker 派生前检查 policy
  - 在 critic 介入前检查 policy
  - 在任务级别限制最多子 agent 数量
- `README`：补充 profile 当前可控制的生命周期边界

## 关键知识

这里的重点不是把多 agent 行为做复杂，而是把“谁能生成子 agent”这个决策从 runtime 逻辑提升成 profile 配置。这样后续就能更清楚地区分：

- runtime：负责执行策略
- profile：负责声明策略

这会比把 worker / critic 派生条件散落在 runtime 分支里更稳。

## 补充知识

1. 生命周期策略和 budget 不是一回事。`budget.max_spawn_depth` 更像是系统级硬约束，而 `sub_agent_policy.max_children_per_task` 更像是当前 profile 的业务装配约束。两者同时存在，能避免“系统允许，但当前 agent 不想这么做”的边界混乱。

2. `critic_review_mode = OnFailure` 这种策略特别适合作为第一阶段落点，因为它能让 critic 的价值先绑定在失败路径，而不是一开始就把成功路径也全部包进更多 agent 开销里。

## 验证

这次主要通过以下方式验证：

- `cargo test`
  - 验证既有测试继续通过
  - 验证 worker spawn 禁用路径
  - 验证 critic 在失败路径上的介入
- `profiles/*.json`
  - 确认 profile 文件中已包含 `sub_agent_policy`

## 未覆盖项

这次没有做：

- 多层 critic / reviewer 链
- 更复杂的 planner / router 派生策略
- 针对不同工具类型的差异化 spawn policy
- 真实并行 sub-agent 调度
