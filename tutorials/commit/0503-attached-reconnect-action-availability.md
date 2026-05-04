# 0503 Attached Reconnect Action Availability

这次提交继续沿着 `AttachedReconnectHandle` 的 runtime-only control plane 往前补，但仍然不改真正的 mutator 语义。目标很窄：在已经有统一 action entrypoint 的前提下，再增加一个“只观察、不执行”的 availability inspection surface。

之前 runtime 已经有：

- `inspect_attached_reconnect_handle(...)`
- `inspect_attached_reconnect_handle_matrix(...)`
- `attempt_attached_reconnect_action(...)`

它们已经足够表达当前边界和 action 语义，但调用方如果只是想问：

- 这个 handle 现在能不能 `Interrupt`？
- 能不能 `DeferredCancel`？
- 能不能 `Release`？

仍然要么自己看 boundary 再解释，要么分别去试 3 个 attempt API。这样会把“单次观察”和“多次 await 组合”混在一起。

这次补的是一个更直接的观察面：

- `inspect_attached_reconnect_action_availability(...)`

返回内容包含：

- 当前 control request 投影
- 当前 attached-handle boundary
- `interrupt`
- `deferred_cancel`
- `release`

三个 action 各自都会给出 typed availability：

- `Available`
- `Blocked(AttachedReconnectHandleInspection)`

实现上，这一步故意沿用现有单次 observation discipline：

- 只读一次 `observe_session_control(...)`
- 继续复用 attached-handle boundary 投影
- 继续复用 matrix observation test hook
- 不通过 fan-out 去调用三个 attempt API

这保证了调用方在一次 inspection 里看到的是同一个 snapshot：如果 observation 之后、返回之前 ownership 或 live boundary 发生变化，这次 inspection 仍然保持先前 snapshot 的一致性，而不是把新旧状态拼在一起。

本次测试锁了几类关键场景：

1. `CurrentOwner`
   - 三个 action 都是 `Available`

2. `Released / Reclaimed / StaleLiveGeneration`
   - 三个 action 都被对应 typed boundary 阻塞

3. `Terminalizing / Cancelled`
   - 三个 action 都被终态边界阻塞

4. `WaitingForApproval`
   - request 和 boundary 仍然可见，当前实现下三个 action 一律被同一个 waiting boundary 阻塞

5. 单次 observation 一致性
   - inspection 先观察到 `CurrentOwner`，随后 claim 被 release，最终返回仍保持当次 snapshot 的 `Available` 结果

这一步没有改：

- `attempt_attached_reconnect_action(...)` 的行为
- interrupt / deferred cancel / release 的底层实现
- deferred queue 行为
- reconnect claim storage
- CLI / core / session / tools / protocol / transport

验证命令：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```
