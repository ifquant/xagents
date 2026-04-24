# 0481: 把 control request inspection 扩成同一族 matrix

这次继续推进 `Phase 34`，但范围仍然严格限制在 runtime-only。

上一刀已经把 approve / deny 的 resolution workflow 收口了，`inspect_control_request(...)` 也已经能投影 active / resolved 的 `ControlRequestRecord`。但 same-process 调用方如果想真正回答下面这些问题，还是要自己手动 fan out：

- 当前有没有 control request？
- 如果有，它现在是 open 还是 resolved？
- 如果我拿着一个旧 `PendingToolApprovalHandle`，它现在还是 current、已经 stale、还是其实只是缺 snapshot？
- 如果当前 session 看起来还能 live attach，为什么 attach/reconnect 最终还是会撞到 ownership conflict？
- 如果现在根本没有 request，是因为 completed / failed / timed-out / cancelled / missing，还是因为 boundary 还停在 waiting？

这说明前面的 inspection 还不够“control-request 视角”。

## 这次做了什么

这次新增了两层 runtime-only matrix projection，专门把“request 状态”和“拒绝原因/边界状态”放进同一族 typed answer。

### 1. session 级 matrix

新增：

- `inspect_control_request_matrix(&SessionId) -> ControlRequestInspectionMatrix`

它会一次性返回两部分：

- `request: Option<ControlRequestRecord>`
- `boundary: ControlRequestBoundaryMatrix`

其中 `boundary` 会显式区分：

- `Attachable`
- `OwnershipConflict`
- `WaitingForApproval`
- `Terminalizing`
- `Cancelled`
- `Completed`
- `Failed`
- `TimedOut`
- `Missing`

也就是说，调用方不需要再自己去拼：

- `inspect_control_request(...)`
- `inspect_claim_aware_reconnect_admission(...)`
- 以及对 boundary 的二次解释

现在只看一个 matrix 就能同时知道：

- 当前 request 本身长什么样
- 当前 session boundary 为什么允许/拒绝后续 same-process control

### 2. handle 级 matrix

新增：

- `inspect_pending_tool_approval_handle_matrix(&PendingToolApprovalHandle) -> PendingControlRequestHandleInspectionMatrix`

它把原来分散在几个 API 里的 handle 状态，压成了一个更直接的 typed answer：

- `Current`
- `MissingSnapshot`
- `StaleHandle`
- `NotWaiting`
- `Cancelled`

而且这些分支不只返回“状态名字”，还会把当前 control-request 视角下真正有用的信息一起带出来：

- 需要时直接返回当前 `ControlRequestRecord`
- stale / current / missing-snapshot 分支会带出 canonical current handle

这样调用方不需要再做“先 inspect handle，再去 inspect current request，再去回读当前 pending handle”的重复胶水。

## 这次为什么不改旧 API

这次刻意没有去替换旧 surface：

- `inspect_control_request(...)`
- `inspect_pending_tool_approval_handle(...)`
- `inspect_claim_aware_reconnect_admission(...)`

也没有去改：

- raw approve / deny API
- attach / reconnect mutator
- CLI / bridge / transport contract

原因很简单：这些旧 API 仍然是更底层、更窄、更稳定的 building block。

这次新加的 matrix 只是更高层的 runtime projection wrapper，目的是给 same-process 调用方一个“少 fan-out、少自己解释边界”的入口，而不是重写底层控制面。

## 测试重点

这次补的 runtime 测试刻意围绕 matrix 本身，而不是重复老测试：

- waiting pending approval 时，matrix 同时给出 open `ControlRequestRecord` 和 `WaitingForApproval` boundary
- live generation 已被当前 claimant 占有时，matrix 直接给出 `OwnershipConflict`
- completed 且无 request 时，matrix 保持 `request = None`，但 boundary 仍然精确保留为 `Completed`
- event-only pending boundary 会落到 `MissingSnapshot`
- stale pending handle 会落到 `StaleHandle`
- resolved pending approval 会落到 `NotWaiting`，同时保留 resolved request summary
- cancelled pending approval handle 会落到 `Cancelled`，同时保留 resolved cancelled request

这能把本次 Phase 34 想要的 stale / ownership / boundary rejection matrix 先锁在 runtime 内部。

## 这次没有做什么

这次仍然没有做：

- approve / deny / cancel / interrupt 的统一 resolver contract
- 新的 CLI control request viewer
- websocket / bridge / remote transport
- core/session public contract 扩张

所以这一步仍然只是 runtime-only groundwork。

## 验证

按这次切片要求执行：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check -- README.md crates/runtime/src/lib.rs notes/claude-code-best-mainline-plan.md tutorials/commit/0481-control-request-inspection-matrix.md
```

## 下一步

有了这层 matrix 之后，Phase 34 后面的真正难点就更集中在一件事上：

- 要不要把 approve / deny / cancel / interrupt 的 resolution lifecycle 再进一步统一

也就是从“统一 inspection 视角”继续推进到“统一 resolution lifecycle”，而不是继续堆更多分散 helper。
