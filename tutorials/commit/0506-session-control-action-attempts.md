# 0506 Session Control Action Attempts

这次提交把上一轮刚补出来的 session-level same-process action availability，再往前推进了一小步：从“能看见现在能不能做”推进到“可以直接尝试做一次 typed action”。

仍然保持范围很窄：

- 只做 runtime-only
- 只做 same-process
- 只覆盖 session scope 当前已经存在的两个动作

也就是：

- `CancelSession`
- `AttachReconnect`

## 新增内容

这次新增的是统一入口：

- `attempt_session_control_action(&SessionId, SessionControlAction)`

以及配套类型：

- `SessionControlAction`
- `SessionControlActionBlocked`
- `SessionControlActionAttemptResult`

这样调用方不再需要自己混着用：

- `inspect_session_control_action_availability(...)`
- `cancel_session(...)`
- `attach_reconnect_session(...)`

而是可以先不管底层细节，直接对一个 `SessionId` 做一次 typed attempt。

## 语义设计

这一步不是重做底层行为，而是把现有行为收成一个统一外壳。

### 1. `CancelSession`

attempt path 会先看当前 session-level availability：

- 如果 `cancel_session` 当前是 `Available`
  - 继续调用现有 `cancel_session(...)`
- 如果当前不是 `Available`
  - 直接返回 typed blocked 结果

另外也保留了最小 race hardening：

- 如果 availability 先看到 `Available`
- 但真正执行 `cancel_session(...)` 时因为状态变化失败
- runtime 会再做一次 availability re-inspection
- 如果此时已经变成 blocked terminal/boundary，就返回 typed blocked
- 只有 reinspection 仍然显示 `Available` 时，才保留原始错误

### 2. `AttachReconnect`

这条路径同样先看 session-level availability：

- 如果当前 `attach_reconnect` 是 `Attachable`
  - 调用现有 `attach_reconnect_session(...)`
- 如果当前已经是 `OwnershipConflict / Waiting / Terminalizing / Cancelled / Completed / Failed / TimedOut / Missing`
  - 直接返回 typed blocked

这里没有重写 attach 行为，只是把现有 `AttachReconnectAttemptResult` 映射回统一 session action attempt surface。

## 为什么这一步重要

上一轮已经有了：

- 单次 observation 的 session control action availability

但调用方仍然要自己做两件事：

1. 看 availability
2. 再手动调对应 direct API

这一步补完以后，runtime-only caller 已经可以直接按 session scope 操作，而不用先退回更细碎的 direct API 组合。

## 测试覆盖

这次补的 targeted tests 主要锁住：

1. attachable attach success
   - unified attempt 与 direct `attach_reconnect_session(...)` 的成功路径一致

2. available cancel success
   - unified attempt 与 direct `cancel_session(...)` 的成功路径一致

3. ownership-conflict attach blocked
   - unified attempt 返回 typed `OwnershipConflict`

4. waiting / terminal / cancelled / completed blocked
   - waiting 走 attach blocked
   - terminalizing / cancelled / completed 走 cancel blocked

这些测试的重点是“统一入口和原 direct API 的结果要对齐”，而不是重新验证 direct API 的底层细节。

## 没有改的内容

这一步没有改：

- CLI
- core / session / tools / protocol
- bridge / transport
- `cancel_session(...)` 和 `attach_reconnect_session(...)` 的底层行为

## 验证命令

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```
