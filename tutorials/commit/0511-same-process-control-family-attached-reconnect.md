# 0511 Same-Process Control Family Attached Reconnect

这次提交继续沿着上一轮的 top-level same-process control action family 往前推进，但范围仍然很窄：只把已经成熟的 attached reconnect 分支并入同一套 family wrapper。

## 背景

前面已经有两类 top-level target：

- session scope
- pending tool approval scope

同时，attached reconnect 这条分支自己其实已经足够成熟：

- `inspect_attached_reconnect_action_availability(...)`
- `attempt_attached_reconnect_action(...)`

而且它已经覆盖了 3 个稳定动作：

- `Interrupt`
- `DeferredCancel`
- `Release`

缺口只是它还没有被 top-level same-process control family 收进来。

## 这次改动

在 `crates/runtime/src/lib.rs` 里扩展了：

- `SameProcessControlActionTarget`
- `SameProcessControlActionAvailability`
- `SameProcessControlActionAvailabilityInspection`
- `SameProcessControlActionAttemptResult`

新增的 family target 是：

- `AttachedReconnect { handle, action }`

它会直接复用现有 attached reconnect surface：

- availability 走 `inspect_attached_reconnect_action_availability(...)`
- attempt 走 `attempt_attached_reconnect_action(...)`

当前仍然只做 top-level wrapper expansion：

- 不替换现有 attached API
- 不改 claim storage
- 不改 queue 行为
- 不改 interrupt / deferred-cancel / release 的底层语义

## 为什么这一步合理

到这里，top-level same-process control family 已经能统一承载 3 条 runtime-only control 面：

- session
- pending tool approval
- attached reconnect

这比让上层调用方自己继续手写 target 分派更稳定，也给后面的 higher-level control-request language 提供了更完整的统一入口。

但这一步仍然刻意不做“抽象过头”的重设计。现在 family 只是包住已经稳定的 typed surfaces，而不是反过来压扁底层语义。

## 测试

这次补的 targeted runtime tests 锁住了 top-level parity：

- attached reconnect interrupt parity
- attached reconnect deferred-cancel parity
- attached reconnect release parity
- attached reconnect blocked-state parity

也就是说，新的 top-level wrapper 必须和现有 attached surface 返回同样的 typed 结果，而不是引入第二套解释。

## 验证

```bash
cargo test -p xagents-runtime --lib same_process_control_action_ -- --nocapture
cargo test -p xagents-runtime --lib
cargo fmt --check
```
