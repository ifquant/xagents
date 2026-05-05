# 0512 same-process control family attached availability parity

这次不是新增一层新语义，而是把已经接进顶层 `same-process control action family` 的 `AttachedReconnect` 分支补齐验证。

## 背景

前一刀里，顶层 family 已经能承载三条线：

- `Session`
- `PendingToolApproval`
- `AttachedReconnect`

并且 `AttachedReconnect` 也已经走进了：

- `SameProcessControlActionTarget`
- `SameProcessControlActionAvailability`
- `SameProcessControlActionAvailabilityInspection`

但如果没有专门的 parity 测试，这条第三分支很容易只是在类型上“接进来了”，而没有真正保证它和底层 `inspect_attached_reconnect_action_availability(...)` 始终一致。

这次就是专门把这个验证补齐。

## 这次补了什么

只改了 `crates/runtime/src/lib.rs` 里的测试，并同步主计划。

补了两类 runtime 回归：

1. attached reconnect 可用态 parity
   - `Interrupt`
   - `DeferredCancel`
   - `Release`

2. attached reconnect 阻塞态 parity
   - 先让旧 handle 在同 generation 上被新 claim 抢走
   - 再验证顶层 same-process availability 和底层 attached reconnect availability 都投影成同一个 `Reclaimed(...)` 阻塞态

## 为什么这一步值得单独提交

这里的风险不在业务逻辑本身，而在“顶层 wrapper 悄悄漂移”。

也就是：

- 底层 attached reconnect inspection 还对
- 顶层 same-process wrapper 也还能编译
- 但其中某个 action 分支接错了字段，或者某个 blocked state 没同步过去

这种问题很隐蔽，因为类型往往还会通过，但调用方看到的统一 availability 就已经和真实 attached reconnect 状态脱节了。

所以要专门补 parity test，而不是只靠已有 attached reconnect 自己的测试。

## 关键知识

这里验证的不是“动作能不能执行”，而是“统一顶层 inspection 是否忠实复用了底层 inspection”。

也就是说，测试重点不是：

- interrupt 会不会成功
- release 会不会成功

而是：

- 顶层 `SameProcessControlActionAvailabilityInspection::AttachedReconnect` 里的 `availability`
- 是否和底层 `inspect_attached_reconnect_action_availability(...)` 的对应字段完全相等

这类 parity test 在做 wrapper 收口时很重要，因为它能防止“上层看起来统一了，实际上偷偷分叉”。

## 验证

这次实际跑过：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```

## 未覆盖项

这次刻意没做：

- 不新增新的 same-process action 分支
- 不改 attached reconnect 底层语义
- 不改 session / pending approval 的 top-level availability 语义
- 不碰 CLI / session crate / core crate / protocol

所以它仍然是一个很窄的主线收口提交：只把 top-level same-process family 对 attached reconnect 这一支的 availability parity 锁住。
