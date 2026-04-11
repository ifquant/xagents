## 背景

前一轮提交已经把 `PlanningArtifact`、`TaskQueue` 和 `TaskStep*` 事件落成了稳定协议，但 runtime 里的真实执行仍然偏“临时态”。

更具体地说，后续 queue steps 只是挂在某个 `Worker` turn 的 `pending_steps` 上。这样虽然能跑简单的 `tool -> tool` 连续步骤，但队列本身并不是真正属于 runtime 的调度状态。

这会带来两个问题：

- queue 的延续依赖单个 worker turn 的局部字段，不像 coordinator / planner 那样是显式 state
- 一旦中间经过 `model` step，后续步骤就容易停住，因为 runtime 会把 model 当成一个天然收束点

## 主要目标

这次提交的目标是把 queue 从“worker turn 的临时副本”提升成“runtime 的 active queue state”，并验证一条更接近 Claude Code 的主线：

- 同一个 queue 可以跨多个 worker turn 持续存在
- `tool -> model -> tool` 这样的线性步骤链可以不中断地继续执行
- 只有真正需要重新判断的时候，才回到 planner

## 改动概览

这次主要改了三个点：

1. 在 `crates/runtime/src/lib.rs` 中新增 `ActiveQueueState`
2. 去掉 `PlannedTurn::Worker` 里的 `pending_steps`
3. 在 queue 成功路径上，统一通过 active queue 继续派发下一步

现在的执行方式是：

- coordinator 产出新的 `PlanningArtifact` 后，runtime 会把其中的 queue 装配成 `ActiveQueueState`
- runtime 从 active queue 里取出下一个 `Planned` step，并把它标记为 `InProgress`
- step 成功后，把该 step 标记为 `Completed`
- 如果 queue 里还有未完成 step，就直接继续消费
- 如果 queue 耗尽，或者遇到 `failure / deny / timeout / review`，再回到 replan

另外，这次顺手把 `SessionMemoryPacket` 的 `open_steps` 生成逻辑也收紧了。它不再只看最后一次 `TaskQueueRecorded`，而是会结合 `TaskStepStarted` / `TaskStepCompleted` / `TaskStepFailed` 去恢复当前仍然打开的步骤。

## 关键知识

### 1. “有 queue 协议”不等于“queue 是 runtime state”

很多系统在早期都会先把 queue 做成一个 planner 输出结构，这一步很重要，但还不够。

如果 queue 只是 planner 的一次性产物，worker 执行完一步以后还要重新 ask planner “下一步是什么”，那本质上还是单步路由系统，只是包了一层更漂亮的数据结构。

真正的多步推进需要：

- queue 在 runtime 里有自己的生命周期
- step 状态可以从 `Planned -> InProgress -> Completed/Failed`
- coordinator 不是每走一步都重新创造下一步

### 2. model step 不应该天然等于“终点”

如果一个 queue 里出现 model step，它可能只是中间整理、提炼、判断的一步，而不是整个任务的最终回答。

因此，这次把成功后的继续条件改成了：

- 只要 active queue 里还有后续 step，就优先继续 queue
- 不因为当前这一步是 `model` 就自动结束

这比“model 一成功就收束”更接近 Claude Code 风格的多步工作流。

## 补充知识

### 1. `VecDeque` 适合管理 turn queue，但不等于 task queue

当前 runtime 里同时有两种队列：

- `turn_queue`: 待执行的 actor turn
- `active_queue`: 当前 planning artifact 对应的 task steps

这两个概念不要混掉。`turn_queue` 是运行时调度顺序，`active_queue` 是任务分解后的工作序列。

### 2. 恢复 open steps 时，单看计划快照通常不够

如果你只记录“当时计划了哪些 step”，而不结合后续的 `started/completed/failed` 事件，就会在 resume / compaction 时误把已经完成的步骤仍然当成 open work。

所以 typed memory 想准确，通常要把：

- 计划事件
- 状态迁移事件

一起看。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test
```

其中新增了一个关键测试：`planner_queue_continues_after_model_step_without_replanning`，验证一条 `tool -> model -> tool` 的 queue 可以在同一个 planning artifact 下连续跑完。

## 未覆盖项

这次还没有覆盖：

- queue append/replace 的更强审计展示
- delegation step 与 active queue 的耦合
- 跨 resume 的 queue 直接恢复执行
- 更复杂的 DAG 或并发 step 调度
