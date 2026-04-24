# 0453: pending approval boundary inspection

这次继续推进 `Phase 26`，但仍然只做 runtime 内部控制面前置事实整理，不做 CLI attach/reconnect，也不做 bridge 协议。

上一阶段我们已经把 live attach admission typed 化了：

- `Attached`
- `NotLive`
- `Cancelled`
- `Terminalizing`

但这里还有一个容易混淆的边界：`WaitingForApproval`。

它和 live session control 很像，因为：

- 调用方仍然知道 `session_id`
- session 也还没真正完成
- 后续还可能继续 approve / deny / cancel

但它又和 live ownership 不一样，因为 runtime 在进入 `WaitingForApproval` 时，已经主动释放了 live ownership。

所以这次要解决的问题是：

- 不改变这个边界的既有语义
- 但让调用方能 typed 地看到“当前是否卡在 persisted approval boundary”

## 这次为什么不能复用 live inspection

如果只看 live attach admission，那么 waiting-for-approval session 的结论只能是：

- `NotLive`

这个结果本身没错，因为 runtime 的确在 pending approval snapshot 写完之后调用了：

```rust
self.unregister_live_session(&session_id, live_session_lease);
```

也就是说：

- waiting-for-approval 不是 retained live ownership
- 这条语义必须保持不变

但如果 runtime 只回答 `NotLive`，控制面调用方就会失去另一个同样重要的事实：

- 这个 session 其实还停在一个可继续处理的审批边界上

所以 live inspection 和 approval inspection 不能混成一个 API。

## 这次新增的 typed inspection API

这次新增了一个 public runtime-only 枚举：

```rust
PendingToolApprovalInspection
```

它当前会显式返回三种状态：

- `Waiting(PendingToolApproval)`
- `NotWaiting`
- `Cancelled { task_id }`

对应的方法是：

```rust
pub async fn inspect_pending_tool_approval(
    &self,
    session_id: &SessionId,
) -> Result<PendingToolApprovalInspection>
```

这个 API 的事实来源不是 live registry，而是 persisted session boundary：

- `session_store.resume(...)`
- `latest_snapshot`
- `resumed_context().pending_tool_approval`

所以它回答的问题不是：

- “当前这个 session 还 live 吗？”

而是：

- “当前这个 session 是否卡在 persisted 的 waiting-for-approval boundary？”

## 为什么要显式区分 `Cancelled`

如果只有：

- `Waiting`
- `NotWaiting`

那被取消过的 session 也会落入 `NotWaiting`，这会把两类完全不同的事实混在一起：

- 根本没有 pending approval boundary
- 原来有过 boundary，但 session 已经被取消，不再允许继续 approve / deny

这对控制面前置判断是不够的。

所以这次保留了显式：

- `Cancelled { task_id }`

这样调用方至少能区分：

- 当前不是 waiting，因为已经 cancelled
- 当前不是 waiting，因为本来就没有 active pending approval boundary

## 这次没有改变什么

### 1. 没有恢复 waiting session 的 live ownership

这是本次最重要的不变量。

waiting-for-approval 仍然会：

- 写 snapshot
- 持久化 `pending_approval`
- 注销 live session ownership

所以一个 waiting session 现在仍然应该表现为：

- `inspect_live_session(...) == NotLive`
- `inspect_pending_tool_approval(...) == Waiting(...)`

这两个结论必须同时成立。

### 2. 没有改变 approve / deny / cancel 语义

`approve_pending_tool_call(...)`、`deny_pending_tool_call(...)`、`cancel_session(...)` 的行为都没有改。

这次只是给调用方补了一个 typed 的只读 inspection surface，方便它在做控制面判断前先看清楚边界。

### 3. 没有新增 CLI 命令

没有增加：

- `xagents-cli inspect-pending`
- `xagents-cli control`
- `xagents-cli attach`

因为一旦 CLI 暴露出来，这个边界就会变成用户承诺，而本阶段目标仍然是 runtime 内部事实整理。

## 这次测试在验证什么

本次新增的测试覆盖四个最小行为：

1. waiting-for-approval session 返回 `Waiting(...)`
2. missing / 非 waiting session 返回 `NotWaiting`
3. cancelled session 返回显式 `Cancelled`
4. waiting-for-approval session 同时满足：
   - `inspect_live_session(...) == NotLive`
   - `inspect_pending_tool_approval(...) == Waiting(...)`

第四条尤其关键，因为它验证的是这次真正想守住的边界：

- pending approval inspection 是 persisted control boundary visibility
- 不是把 waiting session 偷偷重新当成 live session 暴露出来

## 现在 Phase 26 到了什么位置

到目前为止，`xagents` runtime 已经能在同一进程里分别回答两类问题：

### live control 相关

- 当前 live attach admission 是什么
- 当前是否还能拿回 live handle
- 当前 handle 是否还是本 generation

### persisted approval boundary 相关

- 当前是否卡在 waiting-for-approval
- 当前 pending approval 的具体 `PendingToolApproval` 是什么
- 当前是不是已经 cancelled，因此不再存在 active approval boundary

这两类 inspection 分开之后，后续如果真要做 CLI/bridge control plane，语义基础会清楚很多。

但这次仍然没有跨出去：

- 不是 CLI control
- 不是桥接协议
- 不是跨进程 reconnect

它的定位仍然很窄：

- 把 runtime 已经存在的 boundary 做成 typed、可检查、可组合的同进程 inspection surface
