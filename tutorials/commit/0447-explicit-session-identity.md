# 0447: explicit session identity

这次连续收了两个很近的 phase：

- Phase 22: runtime 显式 session identity
- Phase 23: CLI `run --session-id`

它们的目标都一样：把“首轮 session id”从 runtime 内部细节，提升成外部可以主动持有的公开输入。

## 为什么这一步重要

前面已经补到了：

- live tool cancel
- continue-session live cancel
- first-turn live cancel anchor
- live session generation fence
- CLI cancel / approve / deny

但还有一个明显断层：

- `start_task(...)` 还是内部自己生成 `session_id`
- 调用方只有在任务结束或挂起后，才能从 `SessionHandle` 里看到这个 id

这就意味着：

- runtime 内部虽然已经支持“首轮 live session 可取消”
- 但外部如果想在首轮执行尚未结束时控制它，还是缺一个公开 identity 入口

## Phase 22 做了什么

在 `crates/runtime/src/lib.rs` 里新增了两个公开入口：

- `allocate_session_id()`
- `start_task_with_session_id(...)`

其中：

- 原来的 `start_task(...)` 语义不变
- 它现在只是改成先 `allocate_session_id()`，再调用 `start_task_with_session_id(...)`

这样做的好处是：

- 老调用方完全不受影响
- 新调用方如果需要首轮 identity，可以自己先拿 `session_id`

同时，原来那个“首轮 live cancel”测试也不再调用私有 `run_session(...)`，而是改成走新的 public API。这一点很关键，因为它说明首轮 cancel 不再只是内部 helper 才能覆盖的能力。

## Phase 23 做了什么

CLI 的 `run` 现在新增：

- `--session-id <id>`

所以现在有两种启动方式：

默认启动：

```bash
xagents-cli run --profile coding-default "..."
```

显式 identity：

```bash
xagents-cli run --session-id my-session --profile coding-default "..."
```

默认模式仍然自动分配 session id；只有在你明确需要“首轮开始之前就知道这个 id”时，才需要传 `--session-id`。

## 为什么这次还不做 live handle

这是这次刻意控制的边界。

显式 session identity 和 public live handle 不是同一难度的问题：

- 前者只是公开已有主线里已经稳定的 identity 边界
- 后者会引入更复杂的生命周期、attach/reconnect、control ownership 设计

所以这次先把 identity 公开，再往后推进 handle / attach，会稳很多。

## 测试补了什么

这次补了两类验证：

- runtime：显式 session id 会真实写入事件流，首轮 live cancel 也能通过 public API 覆盖
- CLI：`run --session-id` 的参数解析与 help 文案

这样能确保这不是“文档层支持”，而是从 runtime 到 CLI 都真的打通了。
