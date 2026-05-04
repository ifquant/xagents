# 0492: deferred live cancel

这次提交继续沿着 `0488-0491` 的 runtime-only `post_turn` orchestration 主线往前推一小步：

- 不碰 CLI / core / session / protocol
- 不改现有 `cancel_session(...)` / `interrupt_live_session(...)`
- 只让第二个 same-process runtime caller 也能复用已经存在的 generation-scoped command queue

目标很窄：

- 外部已经拿到 `LiveSessionHandle`
- 但这次不要立刻 interrupt 正在跑的 turn
- 而是要求“本轮 turn 结束后、下一轮 follow-up 被消费前”再优雅取消

也就是一个 runtime-only 的 deferred cancel。

## 为什么不能直接复用 immediate cancel

现有两条 cancel 入口各自已经有很清楚的语义：

- `cancel_session(...)`：按 `session_id` 做立即 cancel resolution
- `interrupt_live_session(...)`：按 live generation 做立即 cancel resolution

它们都会尽快把 session 推到 cancelled 终态。

但这次要的不是“尽快打断现在这一轮”，而是：

- 允许当前 turn 自己收尾
- 在共享 turn boundary 再执行 cancel
- 并且不能发明一套新的外部 command surface

前面 `0490/0491` 已经证明：

- `post_turn` hook 可以把 built-in `cancel-session` 放进 generation-scoped queue
- queue 会在 shared turn boundary drain
- stale generation 不会串 queue ownership

所以最合理的做法不是再加一条新的 cancel resolution path，而是把“第二个 runtime caller 的 deferred cancel”也接到同一条 queue 上。

## 这次新增的 runtime API

新增了一个很窄的 runtime-only API：

- `AgentRuntime::cancel_after_current_turn(&LiveSessionHandle, reason)`

它做的事情只有两步：

1. 先验证传入的 `LiveSessionHandle` 仍然对应当前 attachable 的 live generation
2. 然后把现有 built-in `RuntimeCommand::cancel-session` 入到这个 generation 自己的 session-local queue

这里没有新增：

- 新 command kind
- 新 snapshot field
- 新 event
- 新 CLI surface

真正执行取消时，仍然走原来的 shared boundary drain：

- `resolve_recorded_post_turn_outcome(...)`
- `drain_session_command_queue(...)`
- `dispatch_command_with_bookkeeping(...)`
- `run_session_cancel_resolution(...)`

所以 deferred live cancel 和 immediate cancel 最终会投影到同一个 resolved session-cancel control request family。

## generation fence 为什么还要再做一次

虽然 queue 本身从 `0491` 开始已经是 generation-scoped 的，
但如果外部 runtime caller 可以拿着 stale `LiveSessionHandle` 继续入队，
还是会把“本不该拥有当前 generation 的控制者”重新带回来。

所以这次不是只靠 queue key 隔离，而是在 API 入队前先做一次 live ownership admission：

- session 不 live：拒绝
- generation 不匹配：拒绝
- task id 不匹配：拒绝
- 当前 live 已 cancelled / terminalizing：拒绝

这样 stale handle 连排队都排不进去，
自然也不可能把 deferred cancel 错投到更新的一代 live execution。

## 为什么这仍然是 graceful cancel

这次故意没有改掉 immediate cancel 的语义。

对比很清楚：

- `interrupt_live_session(...)`：立即走 cancel resolution，当前 turn 可能直接被打断
- `cancel_after_current_turn(...)`：只入队，不立刻 resolve；等当前 turn 写完 `TurnCompleted` 后，再在共享 boundary drain queue

所以 deferred cancel 的关键行为是：

- 当前 turn 可以正常完成
- 但下一条 follow-up turn 还没来得及消费，就已经被 boundary drain 取消掉

这正是“graceful cancel at the next shared turn boundary”。

## 这次补的回归测试

这次新增四条 targeted runtime tests：

1. `deferred_live_cancel_drains_at_next_post_turn_boundary_before_follow_up_turn_is_consumed`

- live session 正在跑 worker tool turn 时，第二个 caller 先排队 deferred cancel
- 当前 turn 完成后，queue 在 shared boundary drain
- follow-up plan / follow-up tool 不会被消费

2. `deferred_live_cancel_projects_same_resolved_control_request_as_immediate_cancel`

- deferred live cancel 和 immediate live interrupt 最终都投影成同一类 resolved session-cancel control request
- 证明没有偷偷发明第二套 cancel bookkeeping

3. `stale_live_handle_cannot_queue_deferred_cancel_for_newer_generation`

- 同一个 `session_id` 下旧 generation handle 不能给新 generation 排队 deferred cancel
- 当前 generation 仍然可以正常入队

4. `deferred_live_cancel_clears_generation_local_queue_after_finalize`

- deferred cancel 完成后，当前 generation 的 queue state 会被清干净
- 不会留下 session-local stale command

## 这次提交的边界

这次只解决：

- 让第二个 runtime caller 也能复用 generation-scoped post-turn command queue
- 用 runtime-only API 提供 deferred live cancel
- 保持 existing immediate cancel surface 完全不变

没有做：

- attach/reconnect 新 public surface
- 新 control request transport
- queue 持久化 / resume 恢复
- 额外 runtime command 类型
- CLI cancel mode 扩展

所以它仍然是一个很窄的 Phase 35 runtime-only 主线切片。
