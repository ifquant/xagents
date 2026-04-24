# 0484: 给同一 session 的并发 cancel resolution 补确定性覆盖

这次提交是对 `d9780ec` 剩余 review gap 的一个窄收口。

范围故意只留在：

- `crates/runtime/src/lib.rs`
- 主线计划台账
- 本教程

没有去碰 `core/session/cli/tools/protocol`，也没有顺手扩 public API。

## 为什么这一步还要补

`0483` 已经把 session cancel / interrupt 收口成 shared resolution workflow：

- `prepare_session_cancel_resolution(...)`
- `finish_session_cancel_resolution(...)`
- `run_session_cancel_resolution(...)`

顺序调用时，这条线已经满足“已取消复用旧结果”的要求。

但 review 剩下的一个窄问题是：

- 如果两个 caller 真正并发地打到同一个 session
- 而且都在“看到还没 cancelled”之后继续往下走

那只靠顺序测试并不能证明不会重复写：

- `ExecutionEvent::SessionCancelled`
- `SessionSnapshotted`

也不能证明 `inspect_control_request(...)` 最后不会看到彼此矛盾的 cancel 原因。

## 这次先做了什么：先把竞态测试变成确定性的

这次不是先猜实现对不对，而是先在 runtime 测试里把竞态窗口钉死。

做法很克制，只加了一个 `#[cfg(test)]` 内部 hook：

- 让第一个进入 cancel-resolution pending 分支的 caller 在真正 finalize 前暂停
- 第二个 caller 此时可以趁机冲进来

这样测试不再依赖调度器“碰巧撞上”。

这一步很重要，因为并发回归如果只靠 `tokio::spawn(...)` 再期待它偶发复现，长期是不稳的。

## 测试为什么会先暴露真实问题

旧实现里，`run_session_cancel_resolution(...)` 的骨架大致是：

1. 读取 record / snapshot / live state
2. 判断是不是 `AlreadyCancelled`
3. 如果不是，就继续 finalize

问题在于这三步没有 session 级串行化。

所以两个 caller 可能这样交错：

1. caller A 进入 `prepare...`，看到还没 cancelled
2. caller B 进入 `prepare...`，也看到还没 cancelled
3. caller A 写 `SessionCancelled`
4. caller B 再写一遍 `SessionCancelled`

这不是“测试太严格”，而是真的会污染事件流。

## 最小生产修正是什么

修正没有改 public API，只在 runtime 内部补了一个很小的 session 级 guard：

- 给同一个 `session_id` 的 cancel resolution 加内部串行化锁
- 锁的范围只包住 shared cancel-resolution workflow

这样同一个 session 上：

- 第一个 caller 完成 cancel snapshot 之前
- 第二个 caller 不能再并发通过 `prepare_session_cancel_resolution(...)`

于是第二个 caller 只会在第一个 caller 完成后看到：

- `AlreadyCancelled`

然后复用第一次 cancel 的结果，而不是再写第二次 event / snapshot。

这一步为什么算“最小修正”：

- 没改任何 public function signature
- 没改 cancel / interrupt 对外错误语义
- 没引入新的 control request contract
- 只把本来应该是原子的一次 cancel resolution 收紧成 session 内原子

## 这次新增的确定性回归覆盖

### 1. 两个 `cancel_session(...)` 并发命中同一个 live session

测试显式构造：

- 同一个 `session_id`
- 两个不同 cancel caller
- 两个不同 reason

然后断言：

- 两边都得到 `Cancelled`
- 最终只保留一条 `SessionCancelled`
- 最终只保留一条 `SessionSnapshotted`
- 没有意外写出 `SessionCompleted`
- `inspect_control_request(...)` 观察到的 resolved cancel reason 与最终 snapshot 一致

这里故意让两个 caller 使用不同 reason，就是为了防止“虽然重复写了，但因为字符串一样所以看不出来”。

### 2. `cancel_session(...)` 与 `interrupt_live_session(...)` 并发命中同一个 live generation

这个场景更贴近真实操作面：

- 一个 caller 只有 `session_id`
- 另一个 caller 拿着当前 live generation 的 handle

测试同样断言：

- 只产生一条 cancel resolution
- control request 不会出现互相矛盾的 reason
- 没有多余 finalize 痕迹

## 这次没有做什么

这次没有继续做：

- 新的 remote / bridge control plane
- CLI attach/reconnect 改造
- 更大的 stop orchestration 统一抽象
- live cancel 之外的新 ownership surface

也就是说，这一步只是把 `0483` 留下的并发质量缺口补齐，不是重新开一轮控制面设计。

## 验证

本次按任务要求执行：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check -- crates/runtime/src/lib.rs notes/claude-code-best-mainline-plan.md tutorials/commit/0484-concurrent-cancel-resolution-coverage.md
```

## 一个顺手记住的小知识点

并发回归里最容易犯的错，是写出“理论上会并发”的测试，但实际上只是两个 future 恰好顺序执行。

如果你想验证共享 workflow 的 race：

- 最好在真正的临界窗口前后放一个 test-only hook
- 让测试控制交错次序

这样测到的是实现边界，不是调度器心情。
