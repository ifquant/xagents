# 0505 Session Control Action Availability

这次提交开始把前面那条 `AttachedReconnectHandle` runtime-only control 面，往更高一级的 session control surface 接回来，但仍然只做 inspection，不做执行。

目标很窄：对于一个 `SessionId`，调用方现在可以一次性看到：

- 当前 control request 投影
- 当前 session control boundary
- 当前 `cancel-session` 是否可用
- 当前 `attach-reconnect` 是否可用

之前 runtime 已经分别有：

- `inspect_session_control_boundary(...)`
- `inspect_control_request_matrix(...)`
- `inspect_attach_reconnect_admission(...)`
- `inspect_claim_aware_reconnect_admission(...)`

这些已经覆盖了单点观察，但如果调用方想在 session scope 回答“当前能不能 cancel？能不能 attach-reconnect？”，就还得自己拼多条 inspection 结果。

这次补的是一个更高层、但仍然 runtime-only 的只读 surface：

- `inspect_session_control_action_availability(...)`

返回内容包括：

- `request`
- `boundary`
- `cancel_session`
- `attach_reconnect`

其中：

- `attach_reconnect` 直接复用现有 `ClaimAwareReconnectAdmissionInspection`
- `cancel_session` 使用一个更窄的 typed availability enum，表达：
  - `Available`
  - `Cancelled(...)`
  - `BlockedByTerminalizing(...)`
  - `Completed(...)`
  - `Failed(...)`
  - `TimedOut(...)`
  - `Missing`

这里最关键的设计点是：继续坚持 single-observation discipline。

实现顺序是：

1. 只读一次 `observe_session_control(...)`
2. 从同一次 observation 投影出 request
3. 从同一次 observation 投影出 boundary
4. 从同一次 observation 投影出 `cancel-session` availability
5. 直接复用同一次 observation 里的 claim-aware reconnect admission 作为 `attach-reconnect` availability

这样调用方不会因为多次 await 而把“旧 boundary + 新 ownership conflict”之类的状态拼在一起。

这次补的 targeted tests 主要锁了 5 类情况：

1. attachable live session
   - boundary 是 `Attached`
   - `cancel-session` 是 `Available`
   - `attach-reconnect` 是 `Attachable`

2. ownership-conflict live session
   - boundary 仍然是 `Attached`
   - `cancel-session` 仍然 `Available`
   - `attach-reconnect` 则是 `OwnershipConflict`

3. waiting-for-approval
   - request 是 open tool-approval
   - boundary 是 `WaitingForApproval`
   - `cancel-session` 仍然可用
   - `attach-reconnect` 被 waiting boundary 阻塞

4. cancelled / completed terminal states
   - cancelled session 会暴露 resolved session-cancel request
   - `cancel-session` 和 `attach-reconnect` 都返回对应的 typed terminal answer

5. single-observation consistency
   - inspection 先观察到 attachable live session
   - 之后才发生 reconnect ownership claim
   - 最终返回仍然保持当次 snapshot 的 `Attachable`

这一步没有改：

- action 执行本身
- queue 行为
- claim storage
- CLI / core / session / tools / protocol
- bridge / transport surface

验证命令：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```
