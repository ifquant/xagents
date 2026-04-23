# Query / Turn 主循环对齐审计

## 目的

这份文档是 `claude-code-best` 主线对齐计划的第 1 包输出。

它只回答一件事：

`xagents` 当前 `run -> planner/coordinator -> queue -> worker/tool -> merge -> persist -> continue/resume` 这条主循环，到底已经统一到了什么程度，还差哪一段没有真正进入同一条 runtime 主链。

本次审计只看：

- `crates/cli/src/main.rs`
- `crates/runtime/src/lib.rs`
- `crates/session/src/lib.rs`
- `crates/brains/src/lib.rs`

不讨论 CLI 表层兼容，不讨论 `protocol/schema` 暴露层。

## 当前主链入口

### CLI 层有三个相关入口

从 `crates/cli/src/main.rs` 可以确认：

- `Run { profile, input }`
- `Continue { session_id, profile, input }`
- `Resume { session_id }`

它们当前的行为并不完全对称。

### `Run` 与 `Continue` 已经汇入同一条 runtime 主链

`Run`：

- 先加载 profile
- 构建 runtime
- 调 `start_task(...)`

`Continue`：

- 先加载 profile
- 构建 runtime
- 调 `continue_session(...)`

而 `runtime` 里这两个入口最终都会落回同一个内部函数：

- `run_session(...)`

也就是说，新的任务启动与基于已有 session 的继续执行，已经共享同一条执行主循环。

这是当前最重要的“已统一”事实。

### `Resume` 仍然停在只读恢复路径

`Resume` 当前做的是：

- `resume_session(&session_id)` 读取 `SessionRecord`
- `resume_context(&session_id)` 生成 `ResumedContext`
- 打印恢复后的 session/context 信息

它不会进一步进入：

- planner/coordinator
- queue
- worker/tool
- merge

所以当前 `resume` 的定位仍然是：

- 只读恢复与观测入口

而不是：

- 统一 query loop 的继续执行入口

这就是当前主链中最清晰的一条“未统一”边界。

## Runtime 主循环现状

### `run_session(...)` 已经是实际执行中心

`runtime` 的 `run_session(...)` 当前已经承担：

- 为 session/task 建立执行上下文
- 构造初始 `CoordinatorObservation`
- 创建 turn queue
- 驱动 coordinator / worker 的执行循环
- 将 planner、queue、tool、merge、snapshot/persist 串起来

这里说明 `xagents` 已经不是“CLI 调几个 helper 就结束”的状态，而是真正有一条 runtime 中心循环。

### 初始观察已经分成 InitialInput 和 ResumedInput

`run_session(...)` 会根据是否存在 `resumed_context` 分两条入口：

- 无恢复上下文：`ExecutionEvent::SessionStarted` + `CoordinatorObservation::InitialInput`
- 有恢复上下文：先写 `SessionResumed`、`ContextWindowRestored`，再构造 `CoordinatorObservation::ResumedInput`

这说明：

- resumed session 不是纯粹靠字符串提示继续猜
- runtime 已经把恢复态当成显式 observation 类型

这一点是与 `claude-code-best` 主线一致的。

### planner / queue / coordinator 已经进入统一事件流

从 `runtime` 的主链可以确认：

- planner 决策会落成 `PlannerDecisionRecorded`
- queue 更新会落成 `TaskQueueRecorded`
- coordinator 派发会落成 `CoordinatorPlanned`

这些事件又会被 `session` 回放和 trace summary 消费。

因此当前主循环至少在以下部分已经统一：

- planning
- queue update
- coordinator dispatch
- persistence

这不是“局部成功”，而是已经形成了结构化主链。

## Worker / Tool / Merge 主链现状

### tool execution 已经在主循环里，不是旁路 helper

`runtime` 里的工具执行路径当前明确是：

1. `ToolCallStarted`
2. 执行工具
3. 如有 stdout，写 `ToolCallStdoutChunk`
4. 成功则写 `ToolCallCompleted`
5. 产出 `MessageMerged`
6. 产出 `TaskStepCompleted`
7. 再决定是否继续 queue follow-up

这说明工具调用已经不是脱离主链的附属函数，而是 runtime turn loop 的一部分。

### merge 也已经在事件流里

工具成功后不会只把结果留在内存里。

当前路径会显式写：

- `ToolCallCompleted`
- `MessageMerged`
- `TaskStepCompleted`

因此 merge 行为已经进入：

- execution event
- session persistence
- replay / trace 恢复

从主循环角度看，这部分已经比较接近目标状态。

## Session / Resume 主链现状

### `session.resume(...)` 已经是恢复主入口

`session` 当前的 `resume(...)` 会恢复：

- 完整 `events`
- `latest_snapshot`
- `latest_compaction`
- `active_events`
- `planning_trace_summaries`

恢复结果打包成 `SessionRecord`。

这说明 `resume` 不是靠 CLI 临时拼，而是 `session` crate 的正式主能力。

### `resume_context()` 已经把 compaction + active window 转成 runtime 可消费结构

`runtime.resume_context(...)` 现在不是简单返回 summary 文本，而是：

- 调 `session_store.resume(...)`
- 从 `SessionRecord` 生成 `ResumedContext`

`ResumedContext` 里已经有：

- `summary`
- `memory_packet`
- `active_window_start_seq`
- `active_events`
- `turns_completed`
- `final_output`

这说明恢复态已经具备真正参与后续执行的结构化输入。

### 但“恢复执行”仍然要经过 `continue_session(...)`

当前架构里：

- `Resume` 命令只读
- 真正把恢复后的上下文带回 `run_session(...)` 的，是 `continue_session(...)`

所以 `resume` 与 `continue` 的职责目前是分裂的：

- `resume` 负责恢复与展示
- `continue` 负责继续执行

这不一定是错误，但它意味着：

- “恢复上下文”与“恢复后继续进入统一主循环”还没有完全合并成一个第一等入口模型

这是当前 query loop 最值得盯住的边界之一。

## `brains` 在主循环中的地位

### built-in planner 已经是 queue/control 的真正生产者

`brains` 的 `planner_route(...)` 当前直接消费：

- `PlannerContextPacket`
- `PlannerObservation`
- resumed confirmation/source/control history
- `dominant_resume_stop_reason`
- `resumed_append_state`

并返回：

- `PlanningArtifact`
- `QueueUpdateAction`
- frontloaded follow-up/control follow-up artifact

因此 `brains` 不是“独立分析层”，而是已经处在：

- coordinator observation -> planner context -> planning artifact -> queue action

这条主链的中间位置。

### 现有 resumed-confirmation / stop-aware 线仍然属于主线延伸

因为它直接决定：

- 是否 direct resume
- 是否 frontload stop
- append / replace / stop 的 queue action
- replay 如何恢复这些行为

所以这条线当前不能简单降成分析层。  
应该保留为：

- query/turn loop 主线的深化分支

而不是：

- protocol/query 统计面的附属功能

## 这轮审计对三个核心问题的回答

### 1. `continue` / `resume` 是否已经真正进入统一 runtime 主链

答案是：

- `Run` 与 `Continue`：是，已经统一进 `run_session(...)`
- `Resume`：还不是，它目前仍然是只读恢复入口

因此更准确的结论是：

- “继续执行”已统一
- “恢复并继续”仍然分成只读恢复和继续执行两个阶段

### 2. planner / worker / merge / persist 是否存在绕开事件流的捷径

从当前主链看：

- planner 决策会落 `PlannerDecisionRecorded`
- queue 更新会落 `TaskQueueRecorded`
- coordinator 派发会落 `CoordinatorPlanned`
- tool success 会落 `ToolCallCompleted`
- merge 会落 `MessageMerged`
- step 完成会落 `TaskStepCompleted`

所以主路径已经明显走在统一事件流上。

当前没有看到“核心主路径完全绕开事件流”的大洞。

更现实的问题是：

- 有些恢复执行边界仍然要靠入口组合来拼
- 而不是一条从恢复到继续执行完全统一的主路径

### 3. 当前 query loop 最大缺口是行为节点、状态边界，还是回放一致性

当前最大缺口更像：

- 状态边界与入口模型

而不是：

- replay 一致性

原因是：

- replay / compatibility 现在已经做得很多
- 主路径的 planner / queue / tool / merge 事件流也已较完整
- 最明显的未统一点在于 `resume` 仍是只读入口，而 `continue` 才是真正回到主循环

因此当前第一优先缺口不是“再补更多 replay 测试”，而是：

- 把恢复态如何重新进入 query 主链这件事定义得更清楚、更统一

## 已对齐部分

本包审计确认，以下部分已经具备 `claude-code-best` 主线骨架：

- `Run` 与 `Continue` 已共享同一执行主循环
- runtime 已有中心化的 `run_session(...)`
- resumed context 已是结构化 observation，不是字符串补丁
- planner / queue / coordinator / tool / merge / persist 已进入统一事件流
- `session.resume(...)` 与 `resume_context(...)` 已是正式恢复能力

这些部分不应该再被当成“尚未建立主循环”的空白区。

## 仍缺的行为边界

当前最值得继续推进的缺口有两个。

### 1. `resume` 与“恢复后继续执行”的入口模型尚未统一

现在是：

- `resume` 只读
- `continue` 执行

这会让“恢复态到底是不是 query loop 的第一等起点”变得不够直接。

后续实现应优先明确：

- 这种分离是刻意设计，还是阶段性状态
- 如果是阶段性状态，应该在哪一层统一

### 2. resumed 主线与普通主线的连接规则还主要散在 observation / heuristic 组合里

虽然恢复态已经结构化，但当前主链里仍然有大量：

- resumed observation
- provenance/source/control history
- dominant pattern / stop reason

的组合判断。

这本身不一定错误，但说明：

- resumed query loop 仍然比 initial input 主线更复杂

所以后续实现更该做的是：

- 收紧“恢复态进入主链”的统一模型

而不是再去加新的下游统计维度。

## 下一阶段建议

基于这份审计，第 1 包之后的第一实现主题应该是：

- 优先收紧“恢复态重新进入主循环”的边界

而不是：

- 继续沿 `protocol/schema`
- 或继续先补新的 query / aggregate / CLI 暴露

更具体地说，下一轮应优先判断：

- `Resume` 是否应该继续保持只读观察命令
- 还是应该让“恢复后继续进入主链”的入口模型更一致

这是当前 query / turn 主循环里最清晰、也最中心的未收口点。
