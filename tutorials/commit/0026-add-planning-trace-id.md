# 0026 add planning trace id

## 这次改了什么

这次把 planner 决策和后续执行事件真正串起来了。

新增的关键点是：

- `PlanningTraceId`

它会把一次 planner 决策生成的后续执行链关联起来，而不是让我们只能靠时间顺序去猜。

## 现在一条 trace 会经过哪些事件

当 planner 真的做出结构化决策时，runtime 会为这条决策分配一个 `PlanningTraceId`，然后把它透传到：

- `PlannerDecisionRecorded`
- `CoordinatorPlanned`
- `ToolCallRequested`
- `ToolCallApproved`
- `ToolCallDenied`
- `ToolCallStarted`
- `ToolCallStdoutChunk`
- `ToolCallCompleted`
- `ToolCallFailed`
- `MessageMerged`

这意味着以后回放时，可以从 planner 决策直接追到执行结果，而不必靠模糊匹配文本。

## 为什么这一步重要

如果只有 planner 事件，没有 trace 关联，系统虽然“记录了很多东西”，但这些东西还是很难稳定串起来。

举个典型问题：

- planner 选了 knowledge path
- 后面出现了一条 `MessageMerged`

如果没有明确关联，你只能猜这是不是同一条规划产生的结果。

一旦系统复杂起来，有并发、有多轮 turn、有 follow-up，这种猜测会很快失效。

所以 trace id 的意义是把：

- 可观测

推进成：

- 可追踪

## 这次实现的边界

这次没有引入复杂 tracing 系统，只做了一个最小但稳定的协议：

- 只有真的产生了 planner 决策，才分配 `PlanningTraceId`
- 没有 planner 决策的后续事件，trace id 仍然是 `None`

这个策略是有意保守的，因为它不会把所有事件都强行套进同一套追踪模型里。

## 这次怎么验证

执行：

```bash
cargo test
```

重点看这些覆盖：

- 初始自然语言路由到 `knowledge` 时，`PlannerDecisionRecorded -> CoordinatorPlanned -> MessageMerged` 使用同一个 trace id
- resumed 自然语言路由到 `action` 时，也能保留同一条 trace
- 既有 tool / model / resume 路径不回归

## 没做什么

这次没有做这些事情：

- 没把 trace id 单独建索引
- 没做 trace 级可视化
- 没把 compaction / snapshot 直接变成 trace-aware
- 没接外部 observability 平台

## 补充知识

很多系统会在“有结构化事件”之后停住，觉得这已经够可观测了。但只要事件之间缺少稳定关联，你能看到的通常只是很多孤立点，不是一条完整链。

真正对排障和质量比较有用的，往往不是单个事件，而是“从决策到执行结果”的整条 trace。
