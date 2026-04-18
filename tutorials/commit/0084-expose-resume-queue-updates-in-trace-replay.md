# 0084: 在 trace/replay 里把 resumed queue continuation 做成一等节点

这次提交继续沿着 resumed continuation 主线收口，但目标不是新的 runtime 分支，而是让 trace/replay 终于能直接看懂：

- 这一步是普通 planning
  还是
- 这一步其实是在继续一条旧 queue

一句话说：

- 之前：`QueueUpdateAction::Resume` 已经进入事件流，但 trace node 还是统一显示成 `plan`
- 现在：trace node 会把它们显示成 `resume-plan` / `prepared-resume-plan`，summary 里也会记录 `resume_count`

## 为什么要做

上一轮我们已经正式引入了：

- `QueueUpdateAction::Resume`

这已经让底层事件比以前诚实很多了，因为 direct resume 不再伪装成 `Replace`。

但上层回放还是有一个明显问题：

- `xagents trace <session> <trace-id>` 看到的 node kind 仍然只是 `plan`
- CLI 列表页也看不出某条 trace 到底有没有发生过 resumed continuation

这会让 replay 仍然丢掉一个很关键的解释层：

- 用户能从原始 summary 里看到 `action=Resume`
- 但不能从节点类型和 trace summary 里直接看出来“这是恢复旧 queue 的计划节点”

如果目标是更像 Claude Code 的 continuation 诊断体验，这种 resume 语义不该只停留在一个字符串字段里。

## 这次改了什么

### 1. `PlanningTraceNodeKind` 新增 resume-aware node kind

文件：

- `crates/session/src/lib.rs`

这次给 trace node kind 增加了两个显式类型：

- `ResumePlan`
- `PreparedResumePlan`

这样 trace 层现在能区分三件事：

- 普通 planning：`Plan`
- prepared planning：`PreparedPlan`
- resumed queue continuation：`ResumePlan` / `PreparedResumePlan`

这里的 `prepared` 和 `resume` 是两个不同维度：

- `resume` 说明这是恢复旧 queue 的 continuation
- `prepared` 说明这条 continuation 还带着 preplanned control-path 语义

### 2. `TaskQueueRecorded { queue_update_action: Resume }` 不再映射成普通 `plan`

文件：

- `crates/session/src/lib.rs`

`describe_trace_event(...)` 现在会专门判断：

- `queue_update_action == Resume`

然后映射成：

- `ResumePlan`
  或
- `PreparedResumePlan`

也就是说，resume-aware node kind 的 source of truth 仍然是事件本身，不是展示层猜测。

### 3. `PlanningTraceSummary` 新增 `resume_count`

文件：

- `crates/session/src/lib.rs`

这次还顺手给 summary 增加了：

- `resume_count: usize`

它会在遇到：

- `TaskQueueRecorded { queue_update_action: Resume }`

时自增。

这一步的作用不是统计花样，而是让 trace 列表层也能知道：

- 这条 trace 里到底有没有 resume continuation
- 如果有，出现过多少次

### 4. CLI 输出 resume-aware node kind 和 summary

文件：

- `crates/cli/src/main.rs`

CLI 现在会把新 node kind 显示成：

- `resume-plan`
- `prepared-resume-plan`

同时 `print_trace_summary(...)` 也会多打印：

- `trace_resumes=<count>`

这样 `xagents trace` 的列表和详情就都能看出 resumed continuation，而不是只有在原始事件 JSON 里翻 `queue_update_action`。

## 这次新增了什么测试

主要新增了一条 focused session test，并保持原有两条 trace 测试继续通过。

### 1. 新增 `planning_trace_nodes_expose_resume_queue_nodes`

文件：

- `crates/session/src/lib.rs`

这条测试直接构造了一条带：

- `CoordinatorObservationRecorded(preplanned=true)`
- `TaskQueueRecorded(queue_update_action=Resume, preplanned=true)`
- `CoordinatorPlanned(preplanned=true)`

的 trace，然后验证：

- 第一个节点是 `PreparedObserve`
- queue 节点是 `PreparedResumePlan`
- queue summary 包含 `action=Resume`
- `PlanningTraceSummary::from_trace(...)` 里的 `resume_count == 1`

这条测试把“resume continuation 是 trace 一等语义”固定住了。

### 2. 现有 trace 测试继续通过

继续验证：

- 普通 observe/plan/execute/merge 序列没有被误伤
- prepared coordinator 节点仍然保留原语义

这很重要，因为我们不想把所有 `PreparedPlan` 都粗暴重命名成 `PreparedResumePlan`。

## 这次刻意没做什么

这次没有继续做：

- query API 按 `resume_count` 过滤
- aggregate stats 新增 resume 维度
- 为 CLI 增加专门的 `--resume-only` 过滤

原因是这一步先把 replay 语义做成一等节点。

只有 node kind 和 summary 先稳下来，后面的查询维度才值得加。

## 验证方式

这次实际跑过：

```bash
cargo test -p xagents-session --lib planning_trace_nodes_expose_resume_queue_nodes
cargo test -p xagents-session --lib planning_trace_nodes_expose_preplanned_coordinator_nodes
cargo test -p xagents-session --lib planning_trace_nodes_expose_observe_plan_execute_merge_sequence
cargo test
```

## 给新手的两个补充知识点

### 1. 如果一个语义只存在于 summary 字符串里，它通常还不算“一等协议”

很多系统会先把信息塞进一段字符串，比如：

- `action=Resume`

这能帮人看懂，但对程序化消费者并不友好。

更稳的做法是像这次一样继续往前走：

- 先有正式枚举值
- 再有正式 node kind
- 最后 summary 只是展示这个既有语义

### 2. summary 计数类字段最好来自事件回放，而不是单独维护另一份状态

这次的 `resume_count` 没有单独写索引逻辑，也没有在 runtime 里额外记账。

它只是：

- 从 `TaskQueueRecorded { queue_update_action: Resume }` 回放出来

这种做法更稳，因为 source of truth 只有一份。  
只要事件流没错，summary 重建就不会偏；以后如果索引丢了，也能重算回来。
