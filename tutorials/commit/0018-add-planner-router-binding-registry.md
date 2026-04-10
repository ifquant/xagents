# 0018: 为 planner router 增加 binding registry

## 背景

上一版已经让 profile 可以选择 planner router，但选择方式还是枚举。这虽然比全局硬编码更好，但仍然有一个问题：core 类型必须提前知道所有 router 种类。

如果以后要接：

- profile-aware router
- model-backed router
- 某个领域 profile 专用 router

那么继续把所有选项写进 core 枚举，会很快变脏。

## 主要目标

这次提交主要做三件事：

1. 把 profile 里的 router 选择从枚举改成 binding 名称
2. 在 runtime 中增加小型 `PlannerRouterRegistry`
3. 让 CLI 按 profile binding 解析 router

## 改动概览

本次改动包括：

- `AgentProfile` 的 `planner_router` 改为 `planner_router_binding: String`
- 内置 profile JSON 改为使用 `heuristic` / `disabled`
- runtime 新增 `PlannerRouterRegistry`
- registry 内置两个 binding：
  - `heuristic`
  - `disabled`
- `AgentRuntime::planner_router_for_profile(...)` 现在改为通过 registry 解析
- CLI 在 `run` / `continue` 时先构建 built-in registry，再按 profile binding 装配 router
- 新增测试，验证 built-in binding 能解析，未知 binding 会报错

## 关键知识

### 1. 为什么 binding 比枚举更适合扩展

枚举适合选项很少且变化慢的情况，但 planner router 明显更像“可扩展策略点”。用 binding 名称后，core 只需要知道“这里有一个 router binding”，不需要预先知道所有实现细节。

### 2. 为什么 registry 放在 runtime

因为 router 的真实实现是 runtime orchestration 的一部分，而不是 core 类型系统的一部分。core 负责描述配置字段，runtime 负责解释这个字段并装配实际策略，这个分层更合理。

### 3. 为什么先做 built-in registry

这一步的目的不是上复杂插件系统，而是先把“binding -> 实现”这条责任链钉住。等以后要接更多 router，只需要扩 registry 或替换 registry 来源，而不必再回头改 profile 结构。

## 补充知识

配置驱动架构里，一个常见误区是把“可扩展选择”直接编码成枚举。短期方便，长期会让核心类型层承担过多实现细节。更稳的路径通常是：先用 string binding + runtime registry 建边界，再视复杂度决定是否上更完整的插件/注册机制。

## 验证

本次提交用这些命令验证：

```bash
cargo test
cargo test planner_router_registry_resolves_builtin_binding --package xagents-runtime
```

测试会验证：

- `heuristic` 和 `disabled` 都能被 registry 解析
- 未知 binding 会返回错误
- built-in profile 仍能通过完整测试

## 未覆盖项

这次还没有做：

- 动态插件式 router registry
- model-backed binding
- profile 到 router/provider 的远程解析
- registry 与 brain binding 的统一配置层
- 面向领域 agent 的多 router 组合
