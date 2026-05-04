# 0493: deferred live cancel review fix

这次提交不是扩面，而是把 `0492` 上 review 指出的两个语义漏洞收紧：

1. deferred cancel 的 admission 和 enqueue 不是原子动作
2. deferred cancel 已经会在 shared turn boundary 抢先 drain，但持久化的 `TurnCompleted.continue_to_next` 还写成了 `true`

这两个问题都只在 `crates/runtime` 内修，不改 CLI / core / session / protocol，也不发明新的 public API。

## 问题一：admission 和 enqueue 之间有竞态窗口

`0492` 的入口是：

- `AgentRuntime::cancel_after_current_turn(&LiveSessionHandle, reason)`

它本来会先验证：

- `session_id` 仍然 live
- `generation` 仍然匹配
- `task_id` 仍然匹配
- 当前 live 还没有 `cancelled / terminalizing`

然后再把 built-in `cancel-session` 放进 generation-scoped queue。

review 指出的问题是：

- 验证和入队各自独立拿锁
- 中间如果 live generation 已经被 unregister
- API 仍然可能返回 `Ok(())`
- 但 queue 里会留下一个已经没有 owner 的 stale command

这就是“false success + orphaned queued command”。

### 这次怎么补

这次没有改 API 形状，只把内部 admission path 收紧成一个 runtime critical section：

- 先拿 `live_sessions` 锁
- 在同一个临界区里验证 handle 仍然对应当前 generation
- 然后再完成 queue insertion

测试态额外放了一个很窄的 hook，专门模拟：

- admission 刚通过
- 但 enqueue 前当前 generation 被 unregister

修完以后，这种情况下必须：

- 返回 stale-handle error
- 不留下任何 queued command

## 问题二：`TurnCompleted.continue_to_next` 和真实执行结果不一致

deferred live cancel 的目标一直都是：

- 当前 turn 正常收尾
- 但下一条 queued follow-up turn 在被消费前，先由 shared boundary drain 掉 queued cancel

因此如果当前 generation 的 command queue 里已经有会终止 session 的 built-in `cancel-session`，
那么这个 turn 虽然“原本有 follow-up”，
但从持久化语义上看，它并不会真的继续消费下一轮。

`0492` 的问题在于：

- `TurnCompleted` 是先按 pre-drain intent 写入
- 之后 queue 才被 drain
- 所以 event log 里会留下 `continue_to_next = true`
- 但后面实际马上就被 cancel 掉

这会让 event log / snapshot 语义和真实 boundary outcome 分叉。

### 这次怎么补

`record_turn_completed(...)` 现在除了看 post-turn hook 的返回值，还会在 live session 场景检查：

- 当前 generation 的 session-local queue 里，是否已经有会在 shared boundary 抢先 drain 的 cancel command

如果答案是 yes，那么持久化的：

- `ExecutionEvent::TurnCompleted.continue_to_next`

就必须写成 `false`。

这里仍然不改既有 deferred-cancel shape：

- queue 还是原来的 generation-scoped queue
- drain path 还是原来的 shared post-turn boundary
- built-in command 还是 `cancel-session`

只是把“日志里声明会继续”改成“日志里声明真实不会继续”。

## 这次补的回归测试

这次直接锁住了两个 review finding：

1. `deferred_live_cancel_does_not_report_success_if_live_generation_unregistered_before_enqueue`

- 用 test-only hook 精确模拟 admission 和 enqueue 之间 live generation 消失
- 断言 API 返回错误
- 断言 queue 没有 orphaned command

2. `deferred_live_cancel_drains_at_next_post_turn_boundary_before_follow_up_turn_is_consumed`

- 保留 `0492` 的主行为验证
- 但把断言收紧成：
  - worker `TurnCompleted` 必须是 `continue_to_next: false`
  - 不能再接受 `continue_to_next: true`

## 这次提交的边界

这次只处理 review fix：

- deferred live cancel admission/enqueue 原子性
- persisted `TurnCompleted.continue_to_next` 的有效语义

没有处理：

- 新 runtime command 类型
- queue 持久化
- 跨进程 deferred cancel
- attach/reconnect 新 surface
- CLI cancel mode 扩展

所以它仍然是一个很窄的 runtime-only review-fix commit。
