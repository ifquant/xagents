# 0437 - Guard Cancel Terminal State

## 背景

前面已经把 cancel 做成 typed event、硬终态和幂等控制边界。

但还有一个语义缺口：如果一个 session 已经 `Completed` / `Failed` / `TimedOut`，再调用 `cancel_session(...)`，不应该把历史终态改写成 `Cancelled`。

用户中断表达的是“停止还在进行或等待中的工作”，不是“把已经结束的历史改名”。

## 改动

本提交收紧 `AgentRuntime::cancel_session(...)`：

- 如果最新 snapshot 是 `Cancelled`，保持幂等返回。
- 如果最新 snapshot 是 `Completed` / `Failed` / `TimedOut`，返回错误。
- 其它状态仍可取消。

也就是说，cancel 只作用于可中断状态。

## 测试

测试调整为使用 pending approval session 来验证 cancel / continue 边界，而不是先完成 session 再取消。

新增回归：

- 正常完成一个 session。
- 调用 `cancel_session(...)`。
- 断言返回 `cannot cancel terminal session`。

## 边界

这仍然不是实时 abort running process。真正的 running-tool abort 需要独立阶段，把 abort signal 接入 tool executor。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib cancel_session
cargo test -p xagents-runtime --lib continue_session_rejects_cancelled_session
cargo test -p xagents-runtime --lib
cargo fmt --check
```
