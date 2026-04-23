# 0419: 审计 query / turn 主循环，确认 `resume` 仍是未统一边界

按照上一份 `claude-code-best` 主线对齐计划，这次开始真正进入第 1 包：

- Query / Turn 主循环对齐审计

这次没有改行为代码，只做了一件事：

- 把 `xagents` 当前真正的 query loop 主链读清楚，并把“已经统一的地方”和“还没统一的地方”落成文档

## 1. 这次为什么先审 query loop

因为如果主循环边界没有先收紧，后面的：

- tool orchestration
- resumed confirmation
- compaction

都会继续长在局部 heuristic 上，而不是统一 runtime 主链上。

所以按执行顺序，这一包必须先做。

## 2. 这次实际看了哪些代码

这次只看了真正和主循环有关的几层：

- `crates/cli/src/main.rs`
- `crates/runtime/src/lib.rs`
- `crates/session/src/lib.rs`
- `crates/brains/src/lib.rs`

重点确认的是：

- CLI 的 `Run / Continue / Resume` 到底怎么进 runtime
- `run_session(...)` 是否真的是中心执行循环
- planner / queue / coordinator / tool / merge / persist 是否都在同一条事件流里
- `resume` 与 `continue` 的边界到底在哪里

## 3. 这次最重要的发现

### 发现 1：`Run` 和 `Continue` 已经统一

这次最重要的确认是：

- `Run` 最终走 `start_task(...)`
- `Continue` 最终走 `continue_session(...)`

但两者都会落回：

- `run_session(...)`

这意味着：

- 新任务启动
- 基于现有 session 继续执行

已经共享同一条 runtime 主循环。

这是一条非常重要的“已对齐”事实。

### 发现 2：`Resume` 还没有统一进执行主循环

当前 `Resume` 命令做的是：

- 读取 `SessionRecord`
- 生成 `ResumedContext`
- 打印恢复后的状态

它不会继续进入：

- planner
- queue
- worker/tool
- merge

也就是说，当前 `resume` 还是：

- 只读恢复入口

而真正继续执行的入口还是：

- `continue_session(...)`

这就是这次审计里最清晰的一条“未统一边界”。

## 4. 为什么这个边界重要

如果不把这个边界说清楚，后面很容易误判：

- “因为仓里已经有 `resume_context`、`SessionMemoryPacket`、恢复 observation，所以恢复主线已经完全统一了”

其实不是。

更准确地说，当前已经统一的是：

- 恢复态可以被结构化表示
- 恢复态可以被带进执行主链

但还没有完全统一的是：

- “恢复”本身是否就是执行主链的一等入口

现在它还是分成两步：

1. `resume` 观察
2. `continue` 执行

这个设计可以存在，但它必须被明确写成边界，而不是含糊地当作“已经全统一”。

## 5. 这次还确认了哪些主线已经比较稳

这次审计不是只发现问题，也确认了很多已经站稳的部分。

### 1. resumed input 已经是结构化 observation

`run_session(...)` 不是只拿一段字符串继续猜，而是会构造：

- `CoordinatorObservation::ResumedInput`

其中已经带：

- `memory_packet`
- `active_event_count`
- `prior_turns_completed`
- provenance/source/control history
- dominant pattern / stop reason
- resumed append state
- planner prompt

这说明恢复态已经是 runtime 主链的一部分，而不是补丁式附加提示。

### 2. planner / queue / coordinator 已进入统一事件流

这次也确认了主路径里已经稳定落事件：

- `PlannerDecisionRecorded`
- `TaskQueueRecorded`
- `CoordinatorPlanned`

所以 planner 和 queue 不再是“内部瞬时状态”，而是已可回放、可恢复的主链事实。

### 3. tool success / merge 也已进入事件流

工具执行成功之后，当前主路径会继续写：

- `ToolCallCompleted`
- `MessageMerged`
- `TaskStepCompleted`

这说明工具执行和 merge 也已经不是 runtime 外围动作，而是主循环内部行为。

## 6. 这次没有发现的大洞

这次没有发现这种级别的问题：

- planner 主路径大量绕开事件流
- tool 主路径大量绕开事件流
- merge 主要靠内存状态、不落盘
- session/resume 只是 CLI 拼接能力

也就是说，第 1 包的结论不是“主循环还没建立”，而是：

- 主循环已经建立
- 但恢复入口模型还没有完全统一

这是一个重要区别。

## 7. 这次新增了什么文档

新增：

- `notes/query-turn-loop-mainline-audit.md`

这份文档明确写了：

- 当前主循环入口
- `Run` / `Continue` 的统一情况
- `Resume` 仍然是只读恢复路径
- runtime / session / brains 当前已统一到什么程度
- 当前 query loop 的最大缺口更像状态边界，而不是 replay 一致性

## 8. 这次为什么没有直接改代码

因为这次最重要的不是急着补某个 heuristic，而是先把边界判断写准。

如果在没把边界写清楚之前就开始改，很容易又犯两个错：

- 把只读 `resume` 改成执行入口，但没有想清楚 session 语义
- 继续在 resumed-confirmation 细节上补洞，而没有先统一恢复主链入口模型

所以这次先落文档是必要步骤，不是拖延。

## 9. 对下一步的直接影响

第 1 包完成后，下一轮实现不应该先去动：

- `protocol`
- `cli schema`
- query/aggregate 维度

而应该优先回答：

- `resume` 与 `continue` 的当前分离，是稳定设计，还是阶段性状态？
- 如果是阶段性状态，统一应该发生在 CLI、runtime，还是 session 边界？

这就是这次 query / turn-loop 审计真正给后续实现带来的约束。
