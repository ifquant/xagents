# 0154: 收紧 repeated-stop 弱确认的 runtime 门禁

这一提交只改 runtime 里一个很窄的判断：当 `dominant_resume_stop_reason` 已经说明这是 `RepeatedContinuationPreservingConfirmation` 时，弱确认词如 `ok` 不能再靠 `resumed_append_state == Single` 直接 resume，必须回 planner。

这件事看起来像一个小分支，但它其实是在修一个“强信号被弱状态覆盖”的问题。以前这条路只看 `HistoryBasedConfirmation` 和 `Multiple`，于是 repeated-stop dominant + `Single` 会误放行。现在 repeated-stop dominant 也进入 planner fallback，行为就和语义一致了。

## 为什么这样改

repeated-stop 链的含义比 append 状态更强。只要 dominant stop reason 已经明确告诉 runtime 这是 repeated continuation-preserving 的链路，弱确认就不该因为只有一次 append 而绕过 planner。

同时，普通的 `Single` append 仍然保留原来的直接 resume 行为。也就是说，这次不是把所有 `Single` 都收紧，而是只把 repeated-stop 这条链单独收硬。

## 改了什么

### 1. runtime 门禁

`crates/runtime/src/lib.rs` 里的 `weak_status_resume_shortcut_policy` 现在把以下情况都判成 `PlannerFallback`：

- `HistoryBasedConfirmation`
- `RepeatedContinuationPreservingConfirmation`
- `ResumedAppendState::Multiple`

### 2. 针对性测试

补了两层验证：

- helper 级别确认 repeated-stop dominant + `Single` 也必须走 planner
- end-to-end 确认弱确认词 `ok` 在 repeated-stop dominant + `Single` 时不会 direct resume

顺手保留了普通 `Single` append 仍然 direct resume 的既有断言，避免把正常路径一起收紧。

## 这里的一个小经验

这种 policy 修正最好先改最底层 helper，再补一条端到端测试。这样既能证明“规则变了”，也能证明“实际决策链没偏”。

另一个小点是，`matches!` 可以直接把两个 enum 变体放进同一个 OR pattern 里，适合这种“多个强信号都走同一分支”的场景。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib
```

## Not included

- 没有改 planner/router 的其他 repeated-stop 逻辑
- 没有改 history-based confirmation 的既有宽松行为
- 没有扩展任何新的 protocol 字段或 trace 维度
