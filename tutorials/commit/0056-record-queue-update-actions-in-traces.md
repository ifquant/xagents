## 背景

上一轮已经把 queue 提升成了 runtime 的显式 `ActiveQueueState`。这解决了“队列真的能继续执行”的问题，但 trace / replay 侧还有一个缺口：

- 你能看到 `TaskQueueRecorded`
- 你也能看到 queue 里的 steps
- 但你看不出来这次 queue 是“替换旧队列”，还是“在旧队列后面追加”，还是“明确停止”

这会让事件流缺少一个关键控制语义。

## 主要目标

这次提交的目标很收敛：

- 给 `TaskQueueRecorded` 增加 `queue_update_action`
- 让 runtime 在落 queue 事件时，把 `Append / Replace / Stop` 一起记录进去
- 让 session trace detail 能直接把这层语义展示出来
- 补一个运行时测试，证明 `Append` 真的会进入事件流

## 改动概览

本次主要改动：

1. `crates/core/src/lib.rs`
   给 `ExecutionEvent::TaskQueueRecorded` 增加 `queue_update_action`

2. `crates/runtime/src/lib.rs`
   在 coordinator 正常 planning 和 deny 后恢复 planning 两条路径上，落盘 `TaskQueueRecorded` 时都带上 queue update action

3. `crates/session/src/lib.rs`
   trace node summary 现在会把 queue 事件描述成：

   - `action=Replace ...`
   - `action=Append ...`
   - `action=Stop ...`

4. 新增测试
   用一个会输出 `ModelFollowUpDirective { action: Append }` 的 model provider，验证事件流里真的出现了 `TaskQueueRecorded.queue_update_action = Append`

## 关键知识

### 1. “队列内容” 和 “队列更新方式” 是两件不同的事

假设某次 follow-up 后看到一条新 queue：

```text
step-1
step-2
```

这本身并不能说明问题。因为可能有两种完全不同的控制语义：

- `Replace`: 旧队列作废，现在从这条新队列开始
- `Append`: 保留旧队列未完成部分，再把这些步骤接到后面

如果事件里只记录 queue 内容，不记录 update action，replay 就会失真。

### 2. 可回放系统要尽量记录“决策语义”，不要只记录“最终形状”

这是 agent runtime 很容易踩的坑。

如果你只记录：

- planner 最后给了什么 instruction
- queue 最后长什么样

那很多中间控制意图都会丢掉。真正可审计的系统更应该记录：

- 为什么改
- 怎么改
- 改成什么

这次的 `queue_update_action` 就是在补“怎么改”这层。

## 补充知识

### 1. `Append` 很适合 observation-driven follow-up

当某个 step 成功后，model 想说“保留当前工作流，再额外做一步”，`Append` 往往比 `Replace` 更贴切。

例如：

- 先查资料
- 再总结
- 最后补一个 review step

这时 review 更像是在已有队列后追加，而不是完全替换已有计划。

### 2. trace 的 summary 最好优先展示控制信息

对排查系统行为来说，`action=Append` 这类控制信息通常比“队列长度是 3”更重要。因为它更直接回答“为什么系统接下来会这么走”。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test
```

新增的关键测试是：

- `model_follow_up_append_is_recorded_in_queue_events`

它验证 model follow-up 发出的 `Append` directive 会进入 `TaskQueueRecorded` 事件，而不是只在 runtime 内部被消费。

## 未覆盖项

这次还没有覆盖：

- `Stop` action 的专门 golden trace 展示
- query API 对 queue update action 的过滤
- resume/compaction 层对 queue update action 的专门聚合
- delegation 对 queue update action 的单独语义扩展
