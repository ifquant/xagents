# 0496 attached reconnect deferred cancel

这次切的是一个很窄的 runtime-only 相邻片段：让 `AttachedReconnectHandle` 也能做 deferred cancel，但不去改现有 queue 的 ownership model。

## 为什么要补这一刀

前面的 deferred cancel 只接受 `LiveSessionHandle`。这对普通 same-process caller 足够，但对已经通过 `attach_reconnect_session(...)` 拿到 `AttachedReconnectHandle` 的 reconnect owner 来说有个不对称：

- immediate path 已经有 `interrupt_attached_reconnect_session(...)`
- deferred path 却只能退回到裸 `LiveSessionHandle`

这样会绕开当前 reconnect ownership 的显式 admission。

这次的目标不是把 queue 改成 claim-scoped。那会放大语义面，变成“claim 转移时 queued cancel 怎么处理”的另一类问题。这里保持更小的步子：

- enqueue 时校验 reconnect ownership
- queue / drain 仍然完全复用现有 generation-scoped deferred cancel 路径

## 改了什么

只动了 `crates/runtime/src/lib.rs`。

### 1. 把 reconnect ownership 校验提成 action-aware helper

原来只有 interrupt 在用的 claim 校验逻辑，现在变成：

- `validate_reconnect_claim_action(attached_handle, action)`

这样 interrupt 继续走原逻辑，但 deferred cancel 也能复用同一套“当前 claim 是否仍有效”的判断，同时保留动作语义差异的报错文案。

### 2. 新增 claim-aware deferred cancel API

新增：

```rust
pub fn cancel_attached_reconnect_after_current_turn(
    &self,
    attached_handle: &AttachedReconnectHandle,
    reason: String,
) -> Result<()>
```

它只做两件事：

1. 先验证 `AttachedReconnectHandle` 对应的 reconnect ownership 仍然是当前 claim
2. 再把 `attached_handle.live` 交给现有 `enqueue_deferred_live_session_command(...)`

也就是说：

- queue 仍然按 `SessionId + generation` 组织
- built-in command 仍然是 `cancel-session`
- boundary capture / drain / coalesce / cleanup 逻辑完全不变

## 这次锁住的边界

补了 4 组 targeted tests：

1. `attached_reconnect_deferred_cancel_drains_at_next_boundary_before_follow_up_turn`
   - reconnect owner 可以成功排队 deferred cancel
   - 当前 turn 完成后在下一 shared boundary 生效
   - follow-up turn 不会再被消费

2. `released_attached_reconnect_handle_cannot_queue_deferred_cancel_or_leave_orphan_queue`
   - claim 已释放时 admission 直接失败
   - 不会在 generation queue 里留下 orphaned command

3. `older_same_generation_claim_cannot_queue_deferred_cancel_after_reclaim`
   - 同一 generation 上旧 claim 被新 claim 替换后
   - 旧 handle 不能再 defer cancel
   - 新 handle 仍能成功排队

4. `attached_reconnect_deferred_cancel_coalesces_with_existing_live_handle_cancel`
   - attached-handle defer 和 live-handle defer 继续按 generation coalesce
   - 不会因为 admission surface 不同而排出两条 cancel

## 验证

这次按 TDD 做了：

1. 先加测试并跑到红灯，确认缺的是新 API
2. 再补最小实现
3. 跑：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```

## 没做什么

这次刻意没做下面这些更大的事：

- 没把 deferred cancel queue 改成 claim-scoped
- 没在 drain 时再次 revalidate reconnect ownership
- 没改 CLI / session / core / protocol
- 没新增新的 command kind

所以它仍然是一个干净的小片段：只补 enqueue-time ownership admission，不扩控制面的语义半径。
