# 0082: 让 resumed preplanned queue 继续作为 prepared continuation 运行

这次提交补的是一个很具体的 Claude Code 对齐问题：

- 之前：`SessionMemoryPacket` 已经能记住 `active_queue_preplanned`
- 但 resumed session 真正继续执行这条 queue 时，还是会把它当成普通 coordinator planning
- 现在：如果 unfinished queue 本来就是 `preplanned` control-path continuation，direct resume 也会继续按 prepared continuation 落盘

一句话说，这次把“memory 里知道它来自 prepared queue”推进到了“runtime 真按 prepared queue 继续跑”。

## 为什么要做

上一轮我们已经把 `preplanned` queue provenance 放进了：

- `SessionMemoryPacket.active_queue_preplanned`
- resumed planner prompt
- resumed planning artifact payload

但还有一个行为缺口：

- resumed direct queue continuation 的事件链
  还是
- 普通 `CoordinatorObservationRecorded(preplanned=false)`
  + 普通 `PlannerDecisionRecorded(preplanned=false)`

这会导致一个很别扭的结果：

- trace 里前半段能看出这是 prepared control-path continuation
- 一旦 session 中断再恢复，后半段又退回普通 planning

也就是说，系统虽然记得 provenance，却没有真正用它。

如果目标是更像 Claude Code 的 continuation 行为，这种“恢复时语义降级”要尽早修掉。

## 这次改了什么

### 1. `CoordinatorDecision` 新增 `preplanned`

文件：

- `crates/runtime/src/lib.rs`

这次没有新建一套 resume-only 事件逻辑，而是直接把 provenance 收进已有的 coordinator 决策结构：

- `CoordinatorDecision.preplanned: bool`

这样 direct resume 和普通 control-path recovery 都能复用同一套事件落盘逻辑。

### 2. direct resume unfinished queue 时，把 memory provenance 变成 decision provenance

文件：

- `crates/runtime/src/lib.rs`

在 `CoordinatorObservation::ResumedInput` 里，如果命中了：

- request 明确是在说 `continue`
- memory 里还有 unfinished queue
- `planning_artifact_from_memory(...)` 成功恢复 queue

那么 runtime 现在不只是恢复 artifact，还会把：

- `memory_packet.active_queue_preplanned`

转换成：

- `CoordinatorDecision.preplanned`

也就是说，resume 路径终于不只是在“读到 queue 内容”，而是在“读到 queue 的执行语义”。

### 3. 普通 coordinator turn 会消费这份 provenance

文件：

- `crates/runtime/src/lib.rs`

普通 `PlannedTurn::Coordinator` 分支原本固定写：

- `CoordinatorObservationRecorded(preplanned=false)`
- `persist_coordinator_decision(..., preplanned=false)`

这次改成：

- 先从 `CoordinatorDecision` 读出 `decision.preplanned`
- 再把它写进 observation / planner / queue / coordinator-planned 事件

这样做的好处是：

- 不需要额外造一个“resume prepared coordinator”分支
- 也不会把普通 resumed request 误标成 prepared

因为只有真正来自 `active_queue_preplanned=true` 的 direct resume 决策，才会带这个标记。

## 这次新增了什么测试

主要补了两条 runtime 回归。

### 1. 普通 unfinished queue resume 仍然保持 `preplanned=false`

文件：

- `crates/runtime/src/lib.rs`

已有测试：

- `continue_session_can_resume_unfinished_queue_directly`

现在额外断言：

- resumed direct queue 的 `CoordinatorPlanned` 仍然是 `preplanned=false`
- 对应 `CoordinatorObservationRecorded` 里也能看到 `preplanned=false`

这条测试是为了防止我们把“所有 direct resume”都粗暴升级成 prepared continuation。

### 2. preplanned control-path queue resume 会继续保持 `preplanned=true`

文件：

- `crates/runtime/src/lib.rs`

新增测试：

- `continue_session_marks_resumed_preplanned_queue_as_preplanned`

这个场景专门构造了：

1. 一个 low-budget permission-denied control-path recovery
2. 让 preplanned queue 先落盘并执行第一步
3. 在第二步之前中断
4. 再用 `continue` 恢复

测试验证：

- resumed continuation 会出现 `CoordinatorObservationRecorded(preplanned=true)`
- `PlannerDecisionRecorded(preplanned=true)` 会记录这次 direct resume
- `CoordinatorPlanned(preplanned=true)` 也会保持 prepared 语义

这说明 resumed continuation 不再在恢复点语义降级。

## 这次刻意没做什么

这次没有继续做：

- 基于 `preplanned` 再分更多 planner policy
- 为 prepared resume 单独发明新的 event type
- 改 trace summary 的聚合统计

原因很简单：

- 现在先把行为语义做对
- trace / summary / policy 的更细分扩展，应该建立在这条语义已经稳定的前提上

## 验证方式

这次实际跑过：

```bash
cargo test -p xagents-runtime --lib continue_session_can_resume_unfinished_queue_directly
cargo test -p xagents-runtime --lib continue_session_marks_resumed_preplanned_queue_as_preplanned
cargo test
```

## 给新手的两个补充知识点

### 1. provenance 真正有用时，通常要从“可见字段”再推进到“控制语义”

很多系统第一次补 provenance 时，只做到：

- 字段能看见
- trace 能显示

但这还不够，因为 runtime 行为还没变。

只有像这次这样，把 provenance 继续推进成实际决策输入，它才不只是“调试信息”，而是真正的运行时语义。

### 2. 测试中断恢复路径时，要先确认“中断点之后的状态已经被持久化”

这次测试里有个很实际的坑：

- 如果 budget 太低，session 会在 preplanned queue 真正落盘之前就结束

那你恢复到的就不是：

- 一个已持久化的 preplanned queue

而只是：

- 一个还没进入 preplanned 阶段的 earlier state

所以写 resume 测试时，不能只想着“中断后再继续”，还要先确认：

- 你想恢复的那个状态，是否真的已经写进 event log / snapshot / compaction
