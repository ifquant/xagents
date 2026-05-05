# 0510 Same-Process Control Action Availability

这次提交把上一轮刚建立的 top-level same-process control action family，再往前补了一条配套的 inspection wrapper。

## 背景

上一轮已经有了：

- `attempt_same_process_control_action(...)`

它把两类 runtime-only typed attempt 入口收到了一个 family 里：

- session scope
- pending tool approval scope

但 inspection 还是分裂的。调用方如果想先看可用性，仍然要自己判断 target class，再去调用：

- `inspect_session_control_action_availability(...)`
- `inspect_pending_tool_approval_action_availability(...)`

## 这次改动

在 `crates/runtime/src/lib.rs` 里新增：

- `SameProcessControlActionAvailability`
- `SameProcessControlActionAvailabilityInspection`
- `inspect_same_process_control_action_availability(...)`

它接受一个 top-level `SameProcessControlActionTarget`，然后做一层很薄的分派：

- session target 复用现有 session action availability inspection
- pending tool approval target 复用现有 pending action availability inspection

当前不改任何底层行为，只是把 inspection surface 收口成统一入口。

## 返回形式

这个 wrapper 会保留底层 inspection 的完整形状，而不是压平成一组丢失语义的通用字段：

- session target:
  - 返回原始 `SessionControlActionAvailabilityInspection`
  - 同时给出当前 target action 对应的 top-level availability
- pending target:
  - 返回原始 `PendingToolApprovalActionAvailabilityInspection`
  - 同时给出当前 target action 对应的 top-level availability

这样做的原因很简单：

- 顶层调用方获得统一入口
- 底层 typed boundary 语义不丢
- 后续如果继续往 control-request language 收口，不需要把 session/pending 的细节重新发明一遍

## 测试

这次补的 targeted runtime tests 主要锁住 parity：

- session cancel inspection parity
- session attach-reconnect inspection parity
- pending approve inspection parity
- pending deny inspection parity
- blocked-state parity

也就是说，新 wrapper 不能创造新语义，只能忠实投影现有两条 inspection surface。

## 验证

```bash
cargo test -p xagents-runtime --lib same_process_control_action_availability -- --nocapture
cargo test -p xagents-runtime --lib
cargo fmt --check
```
