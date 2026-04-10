# 0016: 抽出 PlannerRouter 扩展点

## 背景

上一版已经让 resumed turn 的 coordinator 能根据 rebuilt planner prompt 做轻量路由，但这些规则还写死在 runtime 里。这样虽然能工作，但下一步如果要做：

- profile-aware 路由
- model-backed planner
- 不同领域 agent 的自定义恢复策略

就会直接把 `runtime` 核心继续写胖。

## 主要目标

这次提交主要做两件事：

1. 把 resumed routing 从硬编码函数抽成正式接口
2. 保留当前 heuristic 作为默认实现

## 改动概览

本次改动包括：

- 在 runtime 中新增 `PlannerRouter` trait
- 新增默认实现 `HeuristicPlannerRouter`
- `AgentRuntime` 新增 `planner_router` 字段和 `with_planner_router(...)`
- coordinator 的 resumed 路由改为调用 `planner_router.route_resumed_request(...)`
- 新增测试，验证自定义 router 可以覆盖默认路由结果

## 关键知识

### 1. 为什么要在 runtime 层抽 trait

因为这里变化的不是某个工具怎么跑，而是“恢复后的请求该被改写成什么 instruction”。这本质上是 planner / coordinator 的职责，所以扩展点应放在 runtime 的 orchestration 层，而不是 tools 层。

### 2. 为什么默认 heuristic 仍然保留

抽接口不等于立刻引入模型。现在保留 `HeuristicPlannerRouter` 有两个现实价值：

- 现有功能不回退
- 后续自定义 router 可以直接拿它做基线比较

这让系统从“只有一套写死逻辑”变成“有默认策略，也有正式替换点”。

### 3. 为什么要加自定义 router 测试

如果没有这条测试，trait 很容易只是形式存在。通过在测试里注入 `FixedPlannerRouter` 并验证输出真的被覆盖，才能证明：

- coordinator 确实走的是接口
- 默认 heuristic 不是唯一入口
- 后续 profile 或模型接入这个点是可信的

## 补充知识

做可扩展 runtime 时，一个很有用的做法是先把“策略”从“机制”里拆出来。机制负责把任务跑完，策略负责决定怎么跑。`PlannerRouter` 就是在做这一步分层。

## 验证

本次提交用这些命令验证：

```bash
cargo test
```

测试中会验证：

- 默认 heuristic 仍能处理 `repeat last output`
- 自定义 `PlannerRouter` 可以把恢复后的请求强制改写成指定 instruction

## 未覆盖项

这次还没有做：

- profile 级 router 选择
- model-backed router
- resume 时按 domain profile 切换不同路由模板
- 复杂 multi-step planner chain
- router 与 budget / permission 的更深联动
