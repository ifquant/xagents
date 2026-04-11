# 0054: 让 runtime 直接连续消费 queue 里的后续 steps

这一步是在上一刀的基础上继续收口。

上一刀已经完成了：

- queue-aware `PlanningArtifact`
- `TaskQueueRecorded` / `TaskStepStarted` / `TaskStepCompleted`
- typed memory packet

但还差最后一个关键点：

- queue 已经“存在于协议中”
- 却还没有“真正连续执行”

也就是说，系统虽然已经知道一条 queue 里可能有多个 step，但 runtime 还主要是在：

- 执行一个 step
- 再回到 planner
- 再拿下一步

这不够像 Claude Code 风格的线性任务推进。

## 主要目标

这一步只解决一个问题：

- 当 `PlanningArtifact.queue` 里已经有后续 `Planned` steps 时，runtime 应该先继续消费这些 pending steps

而不是立刻回到 planner。

## 改动概览

这次主要改在 `crates/runtime/src/lib.rs`。

### 1. `PlannedTurn::Worker` 现在会携带 `pending_steps`

worker turn 不再只知道“当前 step 是什么”，还会顺手带着剩余未执行的 `pending_steps`。

这样 worker 完成当前 step 后，不需要重新扫 event log，也不需要再问 planner 一遍“下一步是什么”。

它已经知道：

- 当前 queue 里下一步还有什么

### 2. 增加 `next_worker_turn_from_pending`

这个 helper 很简单：

- 从 `pending_steps` 里取出下一个 step
- 生成新的 `PlannedTurn::Worker`
- 保留同一个 `planning_trace_id`

这点很重要。

因为如果 queue 内的后续 step 被当成全新 planning trace，那么：

- trace 会被错误切碎
- 用户会误以为这是多次独立规划

而实际上，它们属于同一个 planner artifact。

### 3. 成功路径现在优先继续 queue

这一步最关键的行为变化是：

- `tool`
- `knowledge`
- `action`

这些 step 成功后，如果当前 worker turn 里还有 `pending_steps`，runtime 会优先继续下一步。

只有在以下情况才重新回到 planner：

- queue 已经用完
- 当前 step 失败
- permission deny
- timeout
- review / critic / 其他控制分支介入

这就是线性 queue 真正开始“执行起来”的地方。

## 为什么这里不让 model 回合也默认直接连跑后续 queue

这一步刻意只对已有 queue 中的成功 step 做连续消费，不把 model path 变成无条件自动连跑。

原因是 model path 的停止/继续策略仍然更脆弱，当前系统里它依赖：

- `ModelFollowUpDirective`

如果这里也直接让 model 自动消耗 pending queue，很容易重新引入失控式自旋。

所以这一步保持保守：

- queue continuation 对显式 planned steps 生效
- model follow-up 仍然要求 directive

## 这次新增了什么测试

新增了一个 runtime 测试，验证：

- planner 一次性返回两个 `Tool` steps
- runtime 只记录一次 `TaskQueueRecorded`
- 但会连续产生两次 `TaskStepStarted`
- 也会连续产生两次 `TaskStepCompleted`
- 最终输出来自第二个 step

这个测试很关键，因为它证明了：

- queue 不只是存在于 JSON 协议里
- runtime 已经真的在连续消费 pending steps

## 关键知识

### “有 queue 协议” 和 “真的执行 queue” 是两件事

很多系统升级协议后，看起来已经“支持任务队列”了。

但如果执行器每走一步还是重新回到 planner，那本质上仍然是：

- 单步调度系统

只是把下一步包了一层更好看的壳。

真正的差别在于：

- 执行器能不能在同一个计划对象内部继续推进后续 steps

### trace id 必须跟着 queue continuation 一起保留

如果第二个 pending step 被分配新的 trace id，回放就会失真。

因为用户看到的是：

- 一次规划
- 却拆成多条 trace

这会让调试、审计、resume 都更乱。

所以 queue continuation 必须保留原来的 `planning_trace_id`。

## 补充知识

### 1. 最小增量实现时，先让“剩余步骤跟着 turn 走”很有效

如果还不想直接做完整调度器，把 `pending_steps` 跟在当前 `Worker` turn 上，是一种很务实的过渡方式。

它的好处是：

- 实现简单
- 不需要额外全局状态
- 足够证明 queue 真的能跑

### 2. queue continuation 的默认优先级要保守

这里选择的是：

- 成功时优先继续 pending steps
- 控制分支仍然优先回 planner

这是比较稳的默认值。

如果一开始就把所有情况都强行连续跑 queue，很容易把 deny / timeout / critic 这些分支处理坏掉。

## 验证

这次验证命令：

```bash
cargo test -p xagents-runtime --lib
cargo fmt
cargo test
```

全部通过。

## 未覆盖项

这一步故意没做：

- queue 内 step 的更复杂完成条件判断
- DAG / 并发 queue
- model path 的更激进自动 continuation
- 多层 delegation 调度器

这一步只解决：

- 已经存在的 pending steps 要不要被 runtime 直接连续消费
