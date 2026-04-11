## 背景

上一轮已经把 resume/compaction 升级成了 queue-aware memory：

- `SessionMemoryPacket` 里有 `active_queue`
- 也有 `last_queue_update_action`
- resumed planner prompt 里也能看到 queue 摘要

但这仍然主要是“把信息喂给 planner”。如果用户只是明确地说一句“继续”，系统还要先重新问 planner 一遍“下一步是什么”，这其实还不够像 Claude Code。

## 主要目标

这次提交把 resume 再推进一步：

- 如果 session memory 里仍然有 unfinished queue
- 而且用户的新输入明显是在说“继续”

那么 runtime 直接恢复这条 queue 的执行，不先走 resumed planner route。

## 改动概览

本次主要改动在 `crates/runtime/src/lib.rs`：

1. 新增 continuation request 识别

增加了一个保守的 `request_prefers_resume_queue()`，识别这类 resumed 输入：

- `continue`
- `resume`
- `carry on`
- `what next`
- `继续`
- `接着`

只有命中这类明显 continuation 意图，才会尝试直接恢复 queue。

2. 新增 `planning_artifact_from_memory()`

这个函数会从 `SessionMemoryPacket.active_queue` 构造一个可继续执行的 `PlanningArtifact`：

- 只保留 `Planned / InProgress` 的 steps
- `InProgress` 在 resume 时会重置回 `Planned`
- `goal` / `done_condition` 从 memory 里继承

3. `ResumedInput` 优先 direct resume queue

在 `CoordinatorObservation::ResumedInput` 分支里：

- 先看 memory 里是否还有 unfinished queue
- 再看当前 request 是否属于 continuation intent
- 满足时直接返回一个 queue-backed `CoordinatorDecision`
- 不再先调用 planner router

## 关键知识

### 1. “继续执行” 和 “发起新请求” 不应该走同一条恢复路径

这次最重要的边界不是“能直接恢复”，而是“何时应该直接恢复”。

如果用户输入的是：

- `continue`
- `继续`

那明显更像是在说“把上次没做完的工作接着做”。

但如果用户输入的是：

- `summarize the current state`
- `重新规划这个任务`

这就已经是一个新请求了，应该继续交给 planner。

所以 direct queue resume 一定要保守。

### 2. `InProgress` 的恢复通常要降回 `Planned`

一个任务在中断前处于 `InProgress`，并不意味着恢复后可以“从中间继续执行”。

对大多数工具调用和 model 调用来说，恢复时更稳的做法是：

- 把 `InProgress` 当成“需要重试的未完成步骤”
- 在 resume 时把它重置回 `Planned`

这次就是这么处理的。

## 补充知识

### 1. direct resume 和 planner resume 可以同时存在

这两条路径不是互斥产品路线，而是两种不同的恢复策略：

- direct queue resume：适合“继续未完成工作”
- planner resume：适合“基于历史状态提出一个新请求”

真正成熟的 agent runtime 往往两条都需要。

### 2. 恢复策略要尽量可测试，而不是只靠 prompt

这次专门加了两个测试：

- `continue_session_can_resume_unfinished_queue_directly`
- `resumed_new_request_still_uses_planner_instead_of_restoring_queue`

这样能明确保证：

- continuation 请求会 direct resume
- 非 continuation 请求不会被误判

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test
```

关键测试是：

- `continue_session_can_resume_unfinished_queue_directly`
- `resumed_new_request_still_uses_planner_instead_of_restoring_queue`

## 未覆盖项

这次还没有覆盖：

- 更智能的 continuation intent 识别
- 根据 profile 决定是否允许 direct queue resume
- 跨 delegation 的 unfinished child queue 恢复
- resume 时真正复用旧 trace，而不是为恢复后的 queue 建新 trace
