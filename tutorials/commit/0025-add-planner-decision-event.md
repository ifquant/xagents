# 0025 add planner decision event

## 这次改了什么

这次把 `PlanDecision` 从“运行时内部会用到的结构化对象”，推进成了“真正写进事件流的结构化事件”。

新增的核心事件是：

- `ExecutionEvent::PlannerDecisionRecorded`

它会把 planner 原始决策直接落盘，包括：

- `request`
- `path`
- `instruction`
- `reason`
- `confidence`
- `payload`

## 为什么这一步很重要

如果 `PlanDecision` 只存在于内存里，而事件流里只留下：

- `CoordinatorPlanned.instruction`
- `CoordinatorPlanned.reason`

那很多关键上下文还是会丢：

- planner 原来到底选的是哪条 path
- 当时置信度是多少
- payload 里携带了什么结构化信息

一旦后面换成真实 planner 模型，这些信息就会直接影响：

- 回放
- 审计
- 调试
- planner 质量比较

所以这一步不是“多打一条日志”，而是在把 planner 变成真正可观测的协议层。

## runtime 现在怎么处理

当前流程变成：

1. planner 产出 `PlanDecision`
2. runtime 先写 `PlannerDecisionRecorded`
3. 然后再写 `CoordinatorPlanned`
4. worker 执行最终 instruction

这样做的好处是，原始决策和执行后的编排动作是两条不同语义的事件：

- `PlannerDecisionRecorded`：planner 想怎么做
- `CoordinatorPlanned`：coordinator 最终安排谁去做什么

这两个概念以后可以继续分化，而不会混在一个字段里。

## 这次怎么验证

执行：

```bash
cargo test
```

重点覆盖：

- 初始自然语言路由到 `knowledge` 时，会写 `PlannerDecisionRecorded`
- resumed 自然语言路由到 `action` 时，也会写 `PlannerDecisionRecorded`
- 记录下来的 `path/instruction` 与后续 `CoordinatorPlanned` 一致

## 没做什么

这次没有做这些事情：

- 没新增 planner 专用 snapshot
- 没把 planner 事件单独索引或单独存文件
- 没对 planner decision 做版本号管理
- 没接真实外部 planner 模型

## 补充知识

一个常见误区是：

系统里已经有结构化对象，就以为“将来肯定能调试”。其实如果它没有被持久化，很多线上问题发生后还是根本回不来。

真正可观测的边界，通常至少要满足两件事：

1. 有正式类型
2. 有正式事件
