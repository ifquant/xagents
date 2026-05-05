# 0509 Same-Process Control Action Family

这次提交开始把更高层的 control-request 语言做一层很薄的统一，但仍然严格停留在 runtime-only 范围。

## 背景

前面几轮已经分别补齐了两条 typed attempt 线：

- session scope:
  - `attempt_session_control_action(...)`
  - 当前覆盖 `CancelSession` / `AttachReconnect`
- pending tool approval scope:
  - `attempt_pending_tool_approval_action(...)`
  - 当前覆盖 `Approve` / `Deny`

它们各自已经能给 caller 返回 typed success / blocked 结果，但顶层调用方仍然要先决定“我现在是在 session scope 还是 pending-approval scope”，然后手动挑不同入口。

## 这次改动

在 `crates/runtime/src/lib.rs` 里新增了一层很薄的统一 wrapper：

- `SameProcessControlActionTarget`
- `SameProcessControlActionAttemptResult`
- `attempt_same_process_control_action(...)`

当前这个 family 只覆盖已经存在的两类 target：

- `Session { session_id, action }`
- `PendingToolApproval { handle, action }`

实现刻意保持简单：

- session target 直接分派到现有 `attempt_session_control_action(...)`
- pending target 直接分派到现有 `attempt_pending_tool_approval_action(...)`
- 不重写底层语义
- 不替换原有 API
- 不碰 CLI / protocol / transport surface

## 为什么只做薄 wrapper

这里的目标不是立刻发明一套新的跨层 control plane，而是先把 runtime 内部已经存在的 typed action surfaces 统一到一组更稳定的顶层语言里。

这样后面如果继续往 higher-level control-request surface 收口，可以先复用：

- 一个 family enum
- 一个 family attempt result
- 现有已经验证过的 typed blocked semantics

而不是让上层调用方自己继续维护“先判断 target class，再选不同入口”的分派逻辑。

## 测试

这次补的 targeted runtime tests 主要锁两类东西：

- success parity
  - session cancel
  - session attach-reconnect
  - pending approve
  - pending deny
- blocked parity
  - session blocked attach
  - pending blocked approve

也就是说，新的 family wrapper 必须和现有两个底层 attempt API 保持同样的 typed 结果，而不是引入新的歧义层。

## 验证

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```
