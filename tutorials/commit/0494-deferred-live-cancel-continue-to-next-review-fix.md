# 0494: deferred live cancel `continue_to_next` review fix

## 背景

`0493` 已经补过一轮 review fix：

- deferred live cancel 的 admission 和 enqueue 进入同一个 live-session critical section
- 如果 queue 里已经有会在 shared boundary 抢先 drain 的 cancel，持久化的 `TurnCompleted.continue_to_next` 会写成 `false`

但还剩一个更晚的竞态窗口：

- `record_turn_completed(...)` 先看了一次 queue
- 然后立刻把 `ExecutionEvent::TurnCompleted` 追加到 session store
- 再晚一点才去真正 drain generation-scoped command queue

如果 `cancel_after_current_turn(...)` 正好落在这两个动作之间，
当前 boundary 仍然会先 drain 掉 deferred cancel，
但 event log 里已经留下了 `continue_to_next = true`。

这会让持久化语义和真实 boundary outcome 再次分叉。

## 主要目标

这次只修一个点：

- 让 persisted `TurnCompleted.continue_to_next` 反映当前 shared turn boundary 的真实结果

范围仍然保持很窄：

- 只改 `crates/runtime`
- 不改 CLI / core / session / protocol public API
- 不改变 `cancel_after_current_turn(...)` 的外部调用方式

## 改动概览

这次没有把 `TurnCompleted` 挪到 `SessionCancelled` 后面写，因为那会打乱事件顺序。

真正的做法是把 boundary 改成两步：

1. 先在 runtime 内把当前 live generation 的 deferred command batch 从 queue 里抽出来
2. 再根据这批已经抽出的 command 决定 `continue_to_next`，然后持久化 `TurnCompleted`
3. 最后执行这批抽出的 command

这样有两个直接收益：

- 只要 deferred cancel 在 boundary capture 之前入队，它就会被当前 boundary 吃到，`continue_to_next` 也会写成 `false`
- 如果命令来得更晚，已经错过这次 capture，它会留在 queue 里，等下一次 boundary 再处理；当前 `TurnCompleted` 写 `true` 也就和真实行为一致

为了支撑这个顺序，runtime 里新增了一个很小的中间结构：

- `RecordedTurnCompleted`

它把两样东西绑在一起：

- post-turn hook 的决议
- 当前 boundary 已经抽出的 live command batch

后面的 resolve path 不再重新从共享 queue 里“边看边跑”，
而是只消费这份已经定稿的 batch。

## 关键知识

### 1. “先 capture，后 persist，再 dispatch”比“先 persist，再看 queue”更稳

这次的核心不是再多加一次 queue `peek`，
而是把“当前 boundary 到底会不会继续”的判断建立在一个已经冻结下来的 command batch 上。

只要判断依赖的是共享 queue 的“当前瞬时状态”，
就总会留下“看完以后又来了新命令”的竞态窗口。

把当前 boundary 要处理的 command 先整体拿出来，
相当于给这次 boundary 划出一个明确的 ownership 边界。

### 2. 不要把“race 修复”只写成已有 case 的重复测试

如果测试只覆盖“命令早就排队好了”的场景，
那它只能证明 steady state，证明不了 review 真正指出的 interleaving window。

这次专门加了一个 test-only boundary hook，
让测试可以精确卡在：

- 当前 turn 已完成
- runtime 即将决定这次 boundary 要处理哪些 deferred command

然后由另一个任务在这个窗口里调用：

- `cancel_after_current_turn(...)`

这样测到的才是 review 真正关心的 later-arriving race。

## 补充知识

### 补充 1：为什么没有直接给 queue 上更重的异步锁

这里没有把 `cancel_after_current_turn(...)` 改成 async，也没有额外引入新的 public guard。

原因很简单：

- 用户要求 public API 不变
- 当前问题本质上是 boundary 决策顺序，而不是缺少一个更大的外部控制面

所以这次优先选了更窄的 runtime 内部批次化修复。

### 补充 2：`VecDeque::remove(...).unwrap_or_default()` 在这里代表 boundary ownership transfer

`take_live_session_commands_for_boundary(...)` 不是普通的“读一眼 queue”。

它做的是：

- 把当前 generation 对应的 queue entry 整个从 map 里拿走
- 交给当前 boundary 私有消费

这意味着：

- capture 之前入队的命令归当前 boundary
- capture 之后的新命令会落到新的 queue entry，天然属于下一次 boundary

这个语义比只做 `iter().any(...)` 明确得多。

## 验证

本次实际跑的命令：

```bash
cargo test -p xagents-runtime --lib deferred_live_cancel_arriving_during_post_turn_boundary_keeps_worker_turn_stopped
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check -- crates/runtime/src/lib.rs notes/claude-code-best-mainline-plan.md tutorials/commit/0494-deferred-live-cancel-continue-to-next-review-fix.md
```

其中第一条是这次新增的 race regression，
它在修复前会因为 worker `TurnCompleted.continue_to_next` 仍然是 `true` 而失败。

## 未覆盖项

这次没有处理：

- 新的 runtime command 类型
- deferred command 的跨进程持久化
- CLI live cancel 模式扩展
- attach / reconnect 新控制面
- README 收口

这仍然是一个很窄的 runtime-only review-fix commit。
