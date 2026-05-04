# 0495: deferred live cancel generation-scoped idempotence

## 背景

`0492` 到 `0494` 已经把 deferred live cancel 收口到 runtime-only 的
generation-scoped post-turn command queue：

- stale `LiveSessionHandle` 不能给新 generation 排队
- admission 和 enqueue 在同一个 live-session critical section 内完成
- boundary 会先 capture 当前 generation 的命令批次，再决定
  `TurnCompleted.continue_to_next`

但还有一个语义缺口没有被显式锁住：

- 同一个 `LiveSessionHandle` 连续调用两次
  `cancel_after_current_turn(...)`
- 或者第一条 deferred cancel 已经被当前 boundary capture，第二条同 generation
  cancel 在 drain / cancel-resolution 窗口里又到了

之前 runtime 的行为并不稳定：

- boundary 之前，queue 会真的积出两条 `cancel-session`
- boundary 之后，第二次调用又可能因为 live session 已经被标记
  `cancelled` 而报
  `cannot queue deferred cancel while session ... is not attachable`

虽然最后大多数场景仍只会留下一个可见的 `SessionCancelled`，
但那只是后续 cleanup 偶然把多余命令吞掉了，
不是 deferred-cancel path 自己显式保证的幂等语义。

## 目标

这次只修一个 runtime-only 规则：

- 对同一个 live generation，只允许存在一个 pending deferred cancel

只要这一代已经挂着一个待处理 deferred cancel：

- 后续同 generation `cancel_after_current_turn(...)` 直接 coalesce
  成成功 no-op
- 不再重复往 queue 里塞第二条 `cancel-session`
- 也不再在 capture / drain 窗口里返回“session not attachable”的假错误

范围继续保持很窄：

- 只改 `crates/runtime/src/lib.rs`
- 不改 CLI / core / session / tools / protocol public API
- 立即 cancel API 语义保持不变

## 实现

### 1. 把“是否已有 deferred cancel”从 queue 偶然状态提升成显式 runtime state

runtime 新增了一组 generation-scoped pending 标记，
key 仍然是：

- `session_id`
- `generation`

也就是和现有 live command queue 相同的 owner 粒度。

这个标记解决的是 queue 本身表达不了的窗口：

- boundary capture 会把 queue entry 整个 `remove`
- 但当前 generation 的 deferred cancel 其实还在 drain / resolution 中

如果只看 queue，当下会误以为“没有 pending cancel 了”，
从而让第二次 `cancel_after_current_turn(...)`
重复入队或者报错。

### 2. coalesce 规则直接写在 deferred-cancel admission path

新的 admission 顺序是：

1. 先确认 `LiveSessionHandle` 没有 stale generation / stale task mismatch
2. 计算当前 generation 的 queue key
3. 如果这个 key 已经带着 pending deferred cancel 标记，直接返回 `Ok(())`
4. 只有在“当前 generation 还没有 pending deferred cancel”时，
   才继续要求 live session 处于 attachable 状态，并真正 enqueue

这样语义就明确了：

- stale generation 仍然报错
- 新 generation 仍然可以独立排自己的 deferred cancel
- 同 generation 重复 deferred cancel 永远只会认第一条

### 3. pending 标记要跨 capture 存活，但要在真正结束时清掉

这次没有在 `take_live_session_commands_for_boundary(...)`
里顺手清标记，因为 capture 之后这一代的 cancel 还没真正完成。

真正清理发生在这些地方：

- 当前 generation queue 被最终 cleanup
- live generation unregister
- 测试里的 manual queue pop 把这一代 queue 清空

这样既能保证：

- capture / drain 窗口里后续 cancel 会被 coalesce

也能保证：

- 不会把旧 generation 的 pending 标记带到新 generation

## 测试

这次补了三组 targeted coverage：

1. 同一个 `LiveSessionHandle` 在下一次 boundary 之前连续调用两次
   `cancel_after_current_turn(...)`：
   queue 中只保留一条 deferred cancel，且保留第一条 reason
2. 第一条 deferred cancel 已经进入 boundary drain / cancel-resolution，
   第二条同 generation cancel 在这个窗口里到达：
   调用成功但不会再生成新的 queue residue
3. 旧 generation 挂着 pending deferred cancel 时，
   新 generation 仍然能独立排自己的 deferred cancel，
   两代互不改写

另外还保留了一个 end-to-end regression，
确认 duplicate deferred cancel 最终只会得到：

- 一个 `SessionCancelled`
- 稳定的 final output
- 稳定的 control-request summary

## 验证

本次实际运行：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check -- crates/runtime/src/lib.rs notes/claude-code-best-mainline-plan.md tutorials/commit/0495-deferred-live-cancel-idempotence.md
```

## 未覆盖项

这次没有处理：

- 新的 runtime command 类型
- deferred command 的跨进程持久化
- CLI live cancel 入口扩展
- reconnect / attach 新控制面
- README 收口

本提交仍然只是 Phase 35 runtime-only mainline 的一个窄 review-fix follow-up。
