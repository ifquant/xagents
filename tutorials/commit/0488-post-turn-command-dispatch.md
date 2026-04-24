# 0488: post-turn command dispatch

这次提交把 Phase 35 的 `post_turn` seam 往前推了一小步，但仍然只做一条 runtime-only 竖切片：

- completed worker tool turn
- `post_turn` hook
- 复用现有 runtime command dispatch
- 派发当前 session 的 built-in `cancel-session`
- 在同一个共享 turn boundary 上收成 resolved session-cancel control request

没有扩 CLI，没有新 transport，也没有发明另一套 command helper。

## 为什么这一步现在值得做

`0486` / `0487` 已经证明 `post_turn` hook 可以在统一 turn boundary 上拦 continuation，但那还只是“停下”。

Phase 35 还缺一件更关键的事：

- 让 hook 不只是 stop
- 而是能把已有 runtime orchestration 真正挂到这条边界上

如果这一步还是另写一条 helper 路径，那 `post_turn` seam 就只是一个局部 stop 开关，不是后续 orchestration 的统一落点。

所以这次必须复用已经存在的 runtime command machinery，而不是再造：

- 新的 post-turn transport
- 新的 cancel API 面
- 新的 CLI 命令

## 这次具体怎么收

`crates/runtime/src/lib.rs` 里做了三件窄改动。

### 1. `PostTurnHookContext` 最小增量补 `session_id`

这次 hook 真正要派发的是当前 session 的 `cancel-session`。

所以 context 至少得知道：

- 这是哪个 session

这次只补了 `session_id`，没有顺手把一堆 task / runtime internals 都塞进去，避免把 Phase 35 扩成新的公共 orchestration contract。

### 2. `PostTurnHookDecision` 可以返回 `DispatchCommand(RuntimeCommand)`

这里故意没有发明“cancel current session”这种专用 decision。

hook 返回的是：

- 现有的 `RuntimeCommand`

runtime 在共享 turn boundary 上再走现有的 `dispatch_command(...)`：

- command metadata 还是旧的 registry
- `cancel-session` 还是旧的 built-in command
- session cancel resolution 还是旧的 `run_session_cancel_resolution(...)`

也就是说，这次新增的是“turn boundary 可以挂 command dispatch”，不是“新增了一条 post-turn 专属 cancel 路”。

### 3. dispatch 后直接走终态返回，不再让 follow-up 混进来

worker tool turn 完成时，runtime 可能已经把 follow-up coordinator turn 预排进队列了。

这次竖切片要求的是：

- 当前 worker tool turn 完成
- hook dispatch `cancel-session`
- cancel 先落盘并解析成 session-cancel control request
- 已排队的 follow-up 不得再被消费

所以 runtime 现在会在 post-turn boundary 解析 command dispatch 结果：

- 如果 hook dispatch 的是当前 session 的 `cancel-session`
- runtime 直接返回取消后的 `SessionHandle`
- 不再继续走后面的 queued follow-up / finalize 覆盖路径

这样能避免一个关键错误：

- 先 cancel 了
- 但 run loop 还继续把后续 turn 或 finalize 路径吃掉

## 顺手修掉的一个 control request 优先级问题

这条竖切片跑出来以后，暴露了一个很具体的问题：

- session 已经在 post-turn boundary 上被 cancel
- `inspect_control_request(...)` 却还优先回旧的 resolved tool-approval record

这在“pending approval 与 cancel 天然重叠”的场景里是对的；
但在“tool 已经完成，然后 post-turn hook 再 cancel 当前 session”的场景里，就是错的。

这次把 cancelled boundary 的优先级收紧成：

- 只有当 tool-approval 自己就是 `Cancelled` summary 时，才继续保留那个 overlap 视图
- 否则 cancelled boundary 优先投影成 resolved session-cancel control request

这样两类场景就分开了：

- pending approval 被 cancel：看见 resolved tool-approval(cancelled)
- 已完成 tool turn 之后再 cancel session：看见 resolved session-cancel

## 这次测试怎么锁

这次重点加的是一条完整竖切片测试：

- 第一轮 worker shell tool 成功
- runtime 原本会继续排 follow-up tool
- hook 在 completed worker tool turn 的 post-turn boundary 上 dispatch `cancel-session`
- session 直接变成 `Cancelled`
- `inspect_control_request(...)` 返回 resolved session-cancel
- follow-up coordinator / tool 都没有被消费

同时保留并收紧了两个回归点：

- no-op hook 仍然保留原来的 follow-up 行为
- hook context 现在明确能把 `session_id` 提供给 orchestration decision

## 这一步没做什么

这次仍然没做：

- 新的 runtime command 种类
- command queue
- remote session manager / websocket bridge
- CLI / README 对外暴露
- 更大的 automation framework

所以这仍然只是 Phase 35 的一条窄竖切片：

- 证明 post-turn seam 已经不只是 stop seam
- 它已经能复用现有 runtime command machinery
- 并且能在共享 turn boundary 上落一个真实的 cancel/control-request 行为闭环
