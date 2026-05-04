# 0490: post-turn command queue

这次提交继续沿着 `0488/0489` 的 runtime-only `post_turn` 主线往前推一小步：

- 不新增 public API
- 不碰 CLI / core / session / protocol
- 只在 `runtime` 内把“hook 直接 dispatch command”收口成“先入 session-local queue，再在共享 turn boundary drain”

第一条真实行为仍然只证明一个命令：

- 当前 session 的 built-in `cancel-session`

## 为什么还要补一个 queue

`0488` 已经证明：

- completed worker tool turn
- 可以经 `post_turn` hook
- 复用现有 `RuntimeCommand::cancel-session`
- 并且在 follow-up 被消费前把 session 取消掉

但那一刀还是“hook 里决定，然后 boundary 里立刻 inline dispatch”。

这次要证明的不是新命令，而是 runtime boundary 的形状：

- command 可以先挂到当前 session 的一个很小的 runtime queue 上
- 然后由共享 turn boundary 统一 drain
- 这样后续若要继续加 stop hooks / automation / boundary-local orchestration，就不必把所有行为都写成 hook 内联分支

也就是说，这次提交证明的是：

- runtime 不只能在 hook 里直接做事
- 也能在“当前 turn 已结束、下一条 follow-up 还没被消费”的共享边界上排队并执行 command

## 这次的实现形状

只加了一个很小的 runtime 内部结构：

- `session_command_queues: HashMap<SessionId, VecDeque<RuntimeCommand>>`

它有三个内部 helper：

- enqueue：把 command 挂到当前 session 的队尾
- pop：按 session 取下一条 command，并在队列空时顺手清掉 map entry
- clear：在 session 终止或 drain 提前返回时，确保不留下 stale session-local state

`post_turn` 的变化也很窄：

1. hook 仍然返回原来的 `PostTurnHookDecision::DispatchCommand`
2. `record_turn_completed(...)` / `TurnCompleted.continue_to_next` 语义不变
3. `resolve_recorded_post_turn_outcome(...)` 不再直接 inline dispatch
4. 它先把 command enqueue 到当前 session queue
5. 然后立刻走统一的 drain helper
6. drain helper 继续复用现有 `dispatch_command_with_bookkeeping(...)`

所以真正被复用的路径没有变：

- 还是同一个 `RuntimeCommand`
- 还是同一个 bookkeeping-aware cancel resolution
- 只是“什么时候 dispatch”从 inline branch 变成了 boundary queue drain

## 为什么这仍然是 runtime-only

因为 queue 完全是进程内、session-local、turn-boundary 级别的实现细节：

- 没有新增 schema
- 没有新增 snapshot contract
- 没有新增 CLI surface
- 没有新增 session store 持久化字段

未使用 queue 时，行为保持 no-op：

- 没有 command 被 enqueue
- drain helper 直接返回 `Continue`
- 原有 planner/tool/session 流程不变

## 这次测试锁了什么

这次新增/收紧的 targeted runtime tests 主要锁三件事：

1. `post_turn_command_queue_can_cancel_session_before_follow_up_turn_is_consumed`

- worker tool turn 完成后，`cancel-session` 通过 queue + drain 生效
- session 最终进入 `Cancelled`
- follow-up plan / follow-up shell tool 不会被消费
- 当前 session 的 queue entry 在完成后已经清空

2. `post_turn_command_queue_drains_once_and_clears_session_local_state`

- 事件流里只会看到一次 `SessionCancelled`
- runtime 内的 queue map 最终为空
- 不会把旧 session 的 queued command 留成 stale state

3. 既有 no-op regression 仍保留

- `noop_post_turn_hook_preserves_worker_follow_up_behavior`

它保证没有 command 入队时，follow-up 继续按原来的主线执行。

## 这次没做什么

没有做：

- 通用 automation queue
- 多命令优先级 / 重试 / 延迟调度
- queue 持久化或 resume 恢复
- 新的 runtime command 类型
- 新的 hook public surface

这次只证明一件事：

- `post_turn` 边界已经可以承载最小的 per-session command queue
- 第一条真实命令是 built-in `cancel-session`
- 并且它会在下一条 queued follow-up turn 被消费前完成 drain
