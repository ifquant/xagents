# 0489: post-turn command dispatch review fix

这次提交只修 `0488` 留下的一处 bookkeeping 漏洞，不扩 Phase 35 的边界。

问题很具体：

- worker/tool turn 已经在当前进程里完成
- `TurnCompleted` 也已经写入事件流
- runtime turn compaction checkpoint 也可能刚刚写完
- 但 `post_turn` hook 再 dispatch `cancel-session` 时，cancel path 还是从旧 snapshot 回读 `turns_completed` / `last_compaction_seq`

结果就是 cancelled snapshot 虽然状态对了，但 bookkeeping 可能落回旧值。

## 为什么这会出问题

`0488` 的目标是复用现有 runtime command machinery，而不是为 `post_turn` 单独开一条 cancel helper。

这个方向本身没问题，问题出在 handoff：

- command dispatch 复用了现有 `run_session_cancel_resolution(...)`
- 但 post-turn boundary 刚完成的 turn bookkeeping 只存在于当前 `run_session(...)` 的内存变量里
- cancel resolution 默认只看 persisted snapshot

对于普通外部 `cancel_session(...)`，这没问题；
但对于“刚完成当前 turn，然后立刻在同一个 runtime boundary 里 dispatch cancel”的场景，这个 snapshot 天然是 stale 的。

## 这次怎么修

只补一个很窄的内部 handoff：

- 对外 `dispatch_command(...)` API 不变
- 对外 `cancel_session(...)` / `interrupt_*` API 不变
- runtime 内新增 bookkeeping-aware 的 command dispatch / cancel resolution 内部入口

`post_turn` boundary 在完成：

- `turns_completed += 1`
- `try_compaction_checkpoint(...)`

之后，把当前这组 in-memory bookkeeping 一起传进 command dispatch。

这样 cancel resolution 仍然复用原来的 command / control request 路径，只是不再把 cancelled snapshot 的这两个字段回退到旧 snapshot。

## 回归测试锁了什么

这次把 `post_turn_hook_can_dispatch_cancel_session_after_completed_worker_tool_turn` 收紧成直接检查 cancelled snapshot bookkeeping：

- snapshot state 是 `Cancelled`
- snapshot `turns_completed == 2`
- snapshot `turns_completed` 等于事件流里的 `TurnCompleted` 数量
- snapshot `last_compaction_seq == latest_compaction.seq`
- 并且这个 `last_compaction_seq` 不是 `None`

这样锁住的不只是“外面看起来 cancelled 了”，而是：

- post-turn dispatch cancel 后
- persisted cancelled snapshot 的 bookkeeping
- 确实继承了刚完成 turn 的最新边界

## 这次没做什么

没有做：

- 新 command 类型
- 新 control request 生命周期
- 新 public session-control API
- 新 CLI / README 暴露

这仍然只是 `0488` 的 review-fix follow-up：

- 保留 runtime-command reuse 形状
- 只修 post-turn cancel 的 bookkeeping handoff
- 用更直接的 regression coverage 把洞补上
