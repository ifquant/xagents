# 0017: 为 profile 增加 planner router 选择

## 背景

上一版已经把 resumed routing 抽成了 `PlannerRouter` trait，但还差最后一步：到底用哪个 router，仍然没有进入 profile 配置。这意味着 runtime 虽然有扩展点，但不同 profile 还不能通过配置声明自己要用 heuristic 还是禁用 routing。

如果没有这一步，profile 仍然无法完整表达自己的 resumed planning 策略。

## 主要目标

这次提交主要做三件事：

1. 把 planner router 选择接进 `AgentProfile`
2. 让 CLI 在 `run` / `continue` 时按 profile 装配 router
3. 补测试，验证 `Disabled` profile 会跳过 resumed heuristic routing

## 改动概览

本次改动包括：

- 在 `core` 中新增 `PlannerRouterKind`
- 在 `AgentProfile` 中新增 `planner_router`
- 更新 `coding-default.json` 和 `domain-blank.json`
- runtime 增加 `DisabledPlannerRouter`
- runtime 增加 `planner_router_for_profile(profile)`
- CLI 在加载 profile 后，按 profile 选择 planner router
- 新增测试，验证 `planner_router = Disabled` 时，恢复后的 plain-text 请求不会走 heuristic 路由

## 关键知识

### 1. 为什么 router 选择必须进入 profile

因为 router 不是全局基础设施常量，而是 agent 行为策略的一部分。不同 profile 可能天然需要不同恢复策略：

- coding profile 适合更积极的 heuristic / planner
- 某些 domain blank profile 可能宁可先禁用自动 resumed routing

把它放进 profile，才能真正实现“不同 agent 通过配置组合行为”。

### 2. 为什么先用枚举而不是字符串自由输入

这一步先用 `PlannerRouterKind` 枚举，是为了把边界钉清楚，避免配置面先变得过宽。等后面 router 选择真的变多，再考虑更动态的 registry 或 binding 机制会更稳。

### 3. 为什么 `Disabled` 很重要

很多系统只会加“更强的自动策略”，却忘了保留一个明确的关闭开关。`Disabled` 的价值在于：

- profile 可以显式选择保守模式
- 测试可以验证 heuristic 并不是被 runtime 强制写死
- 后续 domain profile 可以按需渐进启用 resumed routing

## 补充知识

在做配置驱动架构时，一个好原则是：先把“是否启用某类策略”配置化，再把“策略内部怎么做”复杂化。否则系统很容易先堆复杂逻辑，却没有稳固的配置边界。

## 验证

本次提交用这些命令验证：

```bash
cargo test
```

测试里会覆盖：

- 默认 `Heuristic` router 仍正常工作
- `Disabled` router 会跳过 resumed heuristic routing

## 未覆盖项

这次还没有做：

- profile 到自定义 router 实现的更动态绑定
- model-backed router kind
- profile 级 planner prompt 模板差异
- router 与 brains 的联动配置
- 远程/daemon 模式下的 router 装配协议
