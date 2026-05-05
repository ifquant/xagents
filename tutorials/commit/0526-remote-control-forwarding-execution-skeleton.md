# 0526: remote control forwarding execution skeleton

本次提交继续推进 Phase 37，但仍然不碰 websocket、bridge 或 CLI。

## 背景

上一刀已经有：

- transport-neutral request / response / cancel envelope
- manager-side admission skeleton
- request lifecycle record
- manager-side request registry

但 manager 还只能：

- admission
- register
- cancel record

还不能把 remote request 真正送回 runtime execution kernel。  
如果停在这里，Phase 37 仍然只是 explain 层，不是 forwarding shell。

因此这刀补的是 **forwarding execution skeleton**。

## 这次改了什么

### 1. runtime 新增 `forward_remote_control_request(...)`

这个入口做四件事：

1. 先把 request 注册成 `RemoteControlRequestRecord`
2. 如果 request 不是 `Admitted`，直接返回当前 response
3. 如果 request 可以映射到稳定的 runtime execution kernel，就真正执行
4. 把执行后的 response 再回写到 registry

这意味着 manager 现在第一次不只是“看请求”，而是能把一部分 remote request 真正 forward 回 runtime。

### 2. 当前只 forward 已有稳定 execution kernel 的请求

本次刻意只覆盖这几类：

- `CancelSession`
- `ApprovePendingToolApproval`
- `DenyPendingToolApproval`
- `ReleaseAttachedReconnect`
- `InterruptAttachedReconnect`
- `DeferredCancelAttachedReconnect`

这些请求已经在仓库里有稳定的：

- runtime command
- same-process action attempt
- typed blocked / success 语义

所以现在只是把 manager shell 接上去，不会制造第二套执行语义。

### 3. attach / viewer / reconnect 仍停在 admitted registry

这刀故意不把下面三类也一起执行化：

- `AttachController`
- `AttachViewer`
- `ReconnectController`

原因很简单：

- attach 成功后需要更明确的 remote-side response payload
- 现在还不能仓促把本地 handle 或 attach 结果冻结成 transport contract

所以这三类当前仍然只做到：

- admission
- register
- return admitted response

## 为什么这一步先做

因为 Phase 37 的核心不是“立刻做 websocket”，而是先证明：

- manager shell 已经可以承接 remote request
- request registry 会随着 forwarding 结果更新
- execution 语义仍然完全复用现有 runtime kernel

做到了这三点，后面再接 transport 就不会从零开始。

## 新增测试

本次补了三条 runtime 测试：

- `forward_remote_control_request_executes_cancel_session`
- `forward_remote_control_request_executes_pending_approval_approve`
- `forward_remote_control_request_keeps_attach_viewer_as_admitted_only`

这三条正好覆盖：

- 真正执行的 session action
- 真正执行的 pending approval action
- 仍只 admission 的 attach/viewer 分支

## 验证

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
git diff --check
```

## 本次刻意没做

- 不做 websocket / bridge transport
- 不做完整 remote session manager state machine
- 不做 attach controller / reconnect controller 的 transport response payload 定案
- 不做 CLI live-control 表层命令
