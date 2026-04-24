# `claude-code-best` 对照下的 Phase 34 设计：Control Request Foundation

## 背景

`xagents` 当前已经有一批真实可用的 session control surface，但它们还分散在几组不同抽象里：

- pending tool approval 以 `PendingToolApproval` / `PendingToolApprovalHandle` 为中心
- approve / deny 以 call-id 或 request-id resolve helper 为中心
- session cancel 以 `cancel_session(...)` / `interrupt_live_session(...)` 为中心
- same-process reconnect ownership 以 `AttachedReconnectHandle` / `ReconnectOwnershipClaim` 为中心
- inspection 则拆成 pending approval、session boundary、attach/reconnect admission 三套只读 API

这些能力都已经存在于当前实现，不是空白：

- `crates/core/src/lib.rs`
  - `PendingToolApproval.request_id`
  - `ApprovalDecision`
  - `ExecutionState`
  - `ExecutionEvent::ToolCallRequested` / `ToolCallApproved` / `ToolCallDenied` / `SessionCancelled`
- `crates/runtime/src/lib.rs`
  - `inspect_pending_tool_approval(...)`
  - `inspect_pending_tool_approval_handle(...)`
  - `approve_pending_tool_call*`
  - `deny_pending_tool_call*`
  - `cancel_session(...)`
  - `interrupt_live_session(...)`
  - `interrupt_attached_reconnect_session(...)`
  - `inspect_session_control_boundary(...)`
  - `inspect_attach_reconnect_admission(...)`
  - `inspect_claim_aware_reconnect_admission(...)`
  - `attach_reconnect_session(...)`
- `crates/session/src/lib.rs`
  - `pending_tool_approval_from_events(...)`
  - `pending_tool_approval_for_resume(...)`

Phase 34 的任务不是重做这些行为，而是把它们收口成一套 transport-neutral control request model，让后续 runtime、session、CLI、bridge、websocket 都围绕同一组 typed contract 说话。

`claude-code-best` 在这里的参考价值，不是让 `xagents` 直接照搬 remote session manager，而是提醒我们把两件事拆开：

- request lifecycle 本身需要独立 identity 和 response/cancel contract
- transport 只是携带 control request 的一种通道

`RemoteSessionManager.ts` 和 `SessionsWebSocket.ts` 已经体现出这个形状：`control_request` / `control_response` / `control_cancel_request` 共用 `request_id`，而 `interrupt`、permission request 等只是 request kind 的不同实例。`xagents` Phase 34 应该先把这个“生命周期骨架”落到本地 runtime/session typed contract，再谈 remote/bridge。

## 当前实现的真实形状

### 1. 现在已经存在一个“半成型 control request”

pending tool approval 实际上已经是当前最接近 control request 的对象：

- request identity：`PendingToolApproval.request_id`
- request payload：`PendingToolApproval.call` 与相关 trace/task-step 元数据
- waiting state：`ExecutionState::WaitingForApproval`
- resolution：
  - approve: `approve_pending_tool_call(...)` / `approve_pending_tool_call_request_id(...)`
  - deny: `deny_pending_tool_call(...)` / `deny_pending_tool_call_request_id(...)`
  - cancel overlap: `cancel_session(...)` 会让 resolution inspection 返回 `Cancelled`
- persistence：
  - snapshot 可直接存 `SessionSnapshot.pending_approval`
  - replay 侧 `pending_tool_approval_for_resume(...)` 能从事件恢复，并尽量从 snapshot 补回 `request_id`

这说明 Phase 34 不是凭空发明，而是把现有 pending approval 从特例提升成通用骨架。

### 2. 现在的 cancel / interrupt 已经是另一种 control mutation

`cancel_session_with_generation(...)` 已经统一承接三条入口：

- `cancel_session(session_id, reason)`
- `interrupt_live_session(&LiveSessionHandle, reason)`
- `interrupt_attached_reconnect_session(&AttachedReconnectHandle, reason)`

但它们当前还没有独立 request object，只有直接 mutator：

- request identity 只隐含在 `session_id + expected_generation`
- resolution summary 只体现在返回的 `SessionHandle`
- persistence 只落 `ExecutionEvent::SessionCancelled` 和 cancelled snapshot
- request 本身不会进入 snapshot / replay / inspection

这正是当前 control plane 的第二种真实形态：不是“等待外部决定”的 request，而是“立即尝试执行的 control mutation”。

### 3. reconnect claim 不是 request identity，而是 ownership precondition

`AttachedReconnectHandle` 由两部分组成：

- `live: LiveSessionHandle`
- `claim: ReconnectOwnershipClaim`

这里最重要的现有事实是：

- `claim_id` 只说明“当前 same-process reconnect owner 是谁”
- `interrupt_attached_reconnect_session(...)` 先走 `validate_reconnect_claim_interrupt(...)`
- ownership 校验通过后，真正执行的仍然是统一 cancel path

所以 `claim_id` 不应被升级成 control request 的主 identity。  
它属于 request precondition / resolver authority，而不是 request id 本身。

### 4. inspection 现在是分层存在的，但没有统一 request projection

当前只读面已经很多，而且很有价值：

- pending request:
  - `inspect_pending_tool_approval(...)`
  - `inspect_pending_tool_approval_handle(...)`
- unified session boundary:
  - `inspect_session_control_boundary(...)`
- attach/reconnect admission:
  - `inspect_attach_reconnect_admission(...)`
  - `inspect_claim_aware_reconnect_admission(...)`

但这些 API 现在回答的是：

- 当前 boundary 是什么
- 当前 handle 还能不能 resolve
- 当前 attach/reconnect 会被什么挡住

它们还没有回答另一层更统一的问题：

- 当前 session 是否存在 active control request
- 这个 request 的 identity / state / resolvable action / resolution summary 是什么

Phase 34 要补的正是这一层 projection。

## 设计目标

Phase 34 只做 foundation，不做 transport 承诺。

本阶段要得到的结果是：

1. 用一套 typed control request model 统一表达当前 pending approval、cancel、interrupt 这类 control lifecycle。
2. 让 request identity、request state、request resolution summary 各自独立，而不是混在 handle 或 ad-hoc helper 里。
3. 把 reconnect claim 明确降级为 authority/precondition，而不是误当 request identity。
4. 让 runtime/session 能 snapshot、replay、inspect control request，而不要求现在就实现 websocket/bridge protocol。

## 一、Request Identity

### 目标

control request identity 必须回答“哪一个控制请求”，而不是“谁有权做这个动作”。

### 建议 contract

先在 `core` 引入一组最小类型：

- `ControlRequestId`
- `ControlRequestKind`
- `ControlRequestTarget`

其中建议的语义分层如下：

```text
ControlRequestId
  = request 自身 identity

ControlRequestTarget
  = 这个 request 针对谁
  = session / live generation / pending tool call

resolver authority
  = 谁能 resolve 它
  = same-process local / reconnect claim / future remote controller
```

### 建议映射到当前实现

#### Pending approval

- request identity：
  - 直接复用现有 `PendingToolApproval.request_id`
- target：
  - `session_id`
  - `call_id`
  - 可选 `task_id`
- 备注：
  - 这是当前唯一已经具备显式 request id 的 control request

#### Session cancel / interrupt

- request identity：
  - Phase 34 新增独立 `ControlRequestId`
- target：
  - `session_id`
  - 可选 `generation`
- 备注：
  - `generation` 是 target version fence，不是 request id

#### Reconnect-claim-aware interrupt

- request identity：
  - 仍然是 cancel / interrupt request 的 `ControlRequestId`
- target：
  - `session_id + generation`
- authority / precondition：
  - `ReconnectOwnershipClaim { session_id, generation, claim_id }`
- 备注：
  - `claim_id` 只用于证明当前 resolver 仍然有权执行，不进入 request identity

## 二、Request State Machine

### 核心原则

当前 `xagents` 的 control action 至少分成两类：

1. 等待外部决定的 request
2. 立即执行的 control mutation

如果只做一个“waiting / resolved”二态机会把 cancel/interrupt 这类即时控制面压扁。  
所以建议 control request state machine 写成更通用的骨架，再让不同 kind 选择自己会经过哪些状态。

### 建议状态

- `Open`
  - request 已创建，等待 resolve
  - 当前 pending approval 对应这个状态
- `Resolving`
  - runtime 已接受 resolve，正在执行具体 mutation 或 tool continuation
  - approve 后进入 tool execution、cancel 开始落事件时都属于这个阶段
- `Resolved`
  - request 已终结，并带 `resolution summary`
- `Superseded`
  - 旧 request 被更新的 request 或更新的 boundary 取代
  - 当前 stale request-id / stale handle 语义应最终投影到这里
- `Unavailable`
  - 当前 boundary 已不存在，或者从未存在
  - 更偏 inspection 结果，不一定要持久化成 request 状态

### 映射到当前实现

#### Pending approval

- create:
  - `ApprovalDecision::Pending`
  - snapshot 写入 `ExecutionState::WaitingForApproval + pending_approval`
- `Open`
  - `inspect_pending_tool_approval(...) -> Waiting`
- `Resolving`
  - `approve_pending_tool_call*` 或 `deny_pending_tool_call*` 已开始执行
- `Resolved(Approved)`
  - tool 开始执行并最终写 completion / failure / timeout
- `Resolved(Denied)`
  - 写 `ToolCallDenied`
- `Resolved(Cancelled)`
  - session 被 cancel，inspection 返回 `Cancelled`
- `Superseded`
  - request-id mismatch / stale handle

#### Cancel / interrupt

- create + resolve 现在几乎同步发生
- `Open`
  - 可选；Phase 34 可以先把它当成“创建后立刻进入 Resolving”
- `Resolving`
  - `cancel_session_with_generation(...)` 正在校验 generation / terminalizing / terminal guard，触发 running cancellation，写 `SessionCancelled`
- `Resolved(CancelledSession)`
  - cancelled snapshot 已落盘
- `Superseded`
  - expected generation 已过期，或 session 已进入更新 generation
- `Resolved(RejectedByBoundary)`
  - terminal session / stale generation / terminalizing-without-running-cancel 这类 guard 拒绝

### 为什么不用直接复用 `ExecutionState`

`ExecutionState` 描述的是 session state，不是 request state。

例如：

- `ExecutionState::WaitingForApproval` 是 session 当前停在某个 request 上
- 但 cancel request 自己不会让 session 进入 `WaitingForApproval`
- reconnect claim conflict 也不是 session state

所以 Phase 34 需要独立 request state machine，而不是继续把 request lifecycle 借住在 session state 上。

## 三、Request Resolution Summary

### 目标

request resolution summary 只回答“这个 request 最终如何结束”，不负责描述完整 session 终态。

### 建议 contract

建议在 `core` 单独定义：

- `ControlRequestResolutionSummary`
- `ControlRequestResolutionKind`

建议至少覆盖：

- `Approved`
- `Denied { reason }`
- `Cancelled { reason }`
- `Interrupted`
- `RejectedAsStale`
- `RejectedByOwnership`
- `RejectedByBoundary`
- `CompletedWithoutEffect`

### 映射到当前实现

#### pending approval

- approve path:
  - summary 是 `Approved`
  - 后续 tool success/failure/timeout 属于 session continuation outcome，不应和 request summary 混在一起
- deny path:
  - summary 是 `Denied { reason }`
- session cancel overlap:
  - summary 是 `Cancelled { reason }`
- stale handle / stale request-id:
  - summary 是 `RejectedAsStale`

#### session cancel / interrupt

- cancel success:
  - summary 是 `Cancelled { reason }` 或 `Interrupted`
- reconnect claim 失败:
  - summary 是 `RejectedByOwnership`
- stale live generation:
  - summary 是 `RejectedAsStale`
- terminal boundary guard:
  - summary 是 `RejectedByBoundary`
- repeated cancel on already-cancelled snapshot:
  - summary 更接近 `CompletedWithoutEffect`

### 为什么 resolution summary 要独立

当前返回值散在不同类型里：

- `SessionHandle`
- `PendingToolApprovalResolutionInspection`
- typed boundary enums
- `Result<...>` error string

这对当前 same-process API 足够，但对统一 control request lifecycle 不够。  
一旦要做 snapshot/replay/remote protocol，就必须能把“请求如何结束”压缩成稳定的 typed summary。

## 四、Transport-Neutral Runtime Contract

### Phase 34 应提供什么

本阶段建议新增的是 runtime-neutral contract，而不是 websocket schema。

最小 contract 应至少包括：

- `ControlRequestRecord`
  - `request_id`
  - `kind`
  - `target`
  - `state`
  - `summary`
  - `created_at_seq` / `resolved_at_seq` 之类 runtime-local定位信息
- `ControlRequestInspection`
  - 当前 active request
  - 当前最近 resolved request
  - 当前 resolver action 是否允许
- `ControlRequestResolver`
  - approve / deny / cancel / interrupt 这类 runtime action 的统一入口骨架

### 对当前 runtime API 的收口建议

Phase 34 不要求删旧 API。更稳的路径是：

1. 保留现有 public API：
   - `approve_pending_tool_call*`
   - `deny_pending_tool_call*`
   - `cancel_session(...)`
   - `interrupt_live_session(...)`
   - `interrupt_attached_reconnect_session(...)`
2. 在 runtime 内部新增统一投影层：
   - 从 pending approval / cancelled snapshot / live session / reconnect claim 得出 `ControlRequestInspection`
3. 让旧 API 在内部逐步走统一 request resolution helper

### 对当前 session persistence 的收口建议

当前真实情况是：

- pending approval 已能进入 snapshot
- cancel 只落 session event/snapshot，不落 request record
- reconnect claim 完全是 live-only registry，不进入 persistence

Phase 34 的 transport-neutral foundation 应只承诺以下最小事实：

- active control request 可进入 snapshot
- resolved control request 至少能以 summary 形式进入 replay / inspection
- same-process reconnect claim 继续保持 live-only，但作为 authority metadata 可挂到 runtime inspection

也就是说，Phase 34 不必把 reconnect claim 自身持久化成 cross-process lease。  
那属于后续 transport/control-plane 工作。

### 建议的统一 inspection 形状

当前 inspection 可统一映射为：

- `inspect_pending_tool_approval(...)`
  - `ActiveControlRequest::PendingToolApproval`
- `inspect_pending_tool_approval_handle(...)`
  - `ControlRequestResolutionAdmission`
- `inspect_session_control_boundary(...)`
  - `SessionBoundaryProjection`
- `inspect_attach_reconnect_admission(...)`
  - `ControlResolverAdmission` for attach/reconnect
- `inspect_claim_aware_reconnect_admission(...)`
  - `ControlResolverAdmission` + authority conflict

Phase 34 不必删除这些 API，而是要补一个更高一层的 `inspect_control_request(...)` / `inspect_session_control_requests(...)`，让调用方先看统一 request 模型，再决定是否进入旧 API。

## 五、Transport-Specific Future Work

这些内容要明确放到 Phase 34 之外：

- websocket `control_request` / `control_response` / `control_cancel_request`
- remote session manager
- bridge viewer/controller separation
- cross-process reconnect claim recovery
- request subscription / streaming updates

Phase 34 只需要保证未来 transport 有稳定的 runtime contract 可映射。

### 对 `claude-code-best` 的有限参考

`claude-code-best` 已经说明未来 transport 形状至少包含：

- request 发起
- response 回传
- server 端主动 cancel pending request
- interrupt 这类非-permission request 也走 control request envelope

但 `xagents` 当前更现实的顺序应该是：

1. 先把本地 runtime/session 的 control request typed lifecycle 定义清楚
2. 再让 CLI 或 bridge 去消费这个生命周期
3. 最后才决定 websocket / remote protocol 细节

否则就会把 transport envelope 设计提前变成主导，反过来绑死 runtime。

## 建议的数据模型边界

下面是 Phase 34 结束后应成立的边界。

### request identity

- 只回答“这是哪一个 request”
- 不混入 claim ownership
- 不混入 session final state

### request state machine

- 只回答 request 处于 open / resolving / resolved / superseded 哪一类阶段
- 不直接等同于 `ExecutionState`

### resolution summary

- 只回答 request 如何结束
- 不替代完整 session snapshot

### runtime contract

- 要能被 same-process runtime、CLI、session replay、未来 bridge 共用
- 不包含 transport-specific websocket field

### transport-specific work

- 留到 remote/bridge/websocket phase
- 只消费 runtime contract，不反过来主导它

## 对 coding subagent 的直接实现清单

- [ ] 在 `crates/core` 定义最小 control request contract：`ControlRequestId`、`ControlRequestKind`、`ControlRequestState`、`ControlRequestResolutionSummary`。
- [ ] 先把当前 pending approval 映射成第一种 `ControlRequestRecord`，直接复用已有 `PendingToolApproval.request_id`。
- [ ] 在 `crates/runtime` 增加统一 control request inspection，把 pending approval、cancelled boundary、interrupt rejection/stale/ownership rejection 投影成同一组 typed result。
- [ ] 保留现有 `approve/deny/cancel/interrupt` public API，但让它们内部开始产出统一 resolution summary。
- [ ] 在 `crates/session` 增加最小 replay/snapshot 支撑：active request 可恢复，resolved request 至少能以 summary 形式被 inspection 看见。
- [ ] 测试优先级先放在 `core`/`runtime`/`session` 的 typed lifecycle，不做 CLI、bridge、websocket。
- [ ] 明确不在本阶段实现 cross-process reconnect claim persistence、viewer/controller protocol、remote session manager。
