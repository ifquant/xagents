# 0445: live session generation fence

本次提交把 `xagents` 的 live session registry 从“同一个 `session_id` 直接覆盖”收紧成“`session_id + generation lease`”。

## 为什么要做

前两轮我们已经补齐了 live cancel：

- 运行中的 approved tool 可以被 `cancel_session(...)` 中断
- `continue_session(...)` 的 live tool 也能被 cancel
- 首轮 tool 已开始但 snapshot 尚未落盘时，也能命中 live session

但还有一个更细的并发洞：

- 老的一次 run 结束时会执行 `unregister_live_session(&session_id)`
- 如果同一个 `session_id` 上已经启动了新的 run，旧 run 的 stale finally 理论上可以把新 run 的 live entry 一起删掉

这类问题和 `claude-code-best` 里的 `QueryGuard` 是同一个范式：不是“有没有 cancel”，而是“谁拥有这次 cleanup 的资格”。

## 这次改了什么

`crates/runtime/src/lib.rs` 里新增了两层约束：

1. `LiveSessionState` 增加 `generation`
2. `register_live_session(...)` 返回 `LiveSessionLease`

之后所有敏感操作都改成按 generation 生效：

- `unregister_live_session(...)`
- `live_session_cancelled_handle(...)`
- `mark_live_session_terminalizing(...)`

也就是说，只有当前 run 拿着正确的 lease，才能：

- 读到自己的 cancelled handle
- 把自己标成 terminalizing
- 在 finally 里真正移除 live entry

如果是旧 run 的 stale cleanup，就会被静默忽略，不再误伤新 generation。

## 测试怎么补

这次没有再走重型端到端并发场景，而是补了两个直接命中 ownership 的 runtime 回归测试：

- stale unregister 不会移除新 generation
- stale generation 看不到新 generation 的 cancelled handle

这样可以稳定锁住最关键的语义，不把测试脆弱性引进来。

## 这一步的边界

这次只收口 runtime 内部 ownership fence，还没有做：

- public live handle
- CLI `cancel` / `approve` / `deny`
- 真正的 live attach / reconnect control plane

这些仍然是后续主线，但应该建立在 ownership fence 已经可靠的前提上。
