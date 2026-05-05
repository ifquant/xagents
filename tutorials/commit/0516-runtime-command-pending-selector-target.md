# 0516: 把 pending approval runtime command target 收紧成 selector

这次继续推进 Phase 36，但没有再扩 command 数量，而是收紧 command 输入边界。

## 背景

上一刀已经把 pending approval 的 `approve/deny` 接进 `RuntimeCommand`。

但当时的 `PendingToolApprovalCommandTarget` 还带着三块东西：

- `session_id`
- `task_id`
- 整块 `PendingToolApproval`

这对 runtime 内部当然能工作，但对后续 command family / transport-neutral control plane 来说，负担太重了。

问题不在“能不能序列化”，而在“是不是把过多运行时状态抬成了 contract”。

## 主要目标

把 pending approval runtime command target 改成真正的 selector 输入：

- `session_id`
- `call_id`
- `request_id: Option<_>`

也就是：

- 有 `request_id` 时，按 `request_id` 解析
- 没有 `request_id` 时，回退到 legacy `call_id`

## 改动概览

### 1. core contract 改成 selector

`crates/core/src/lib.rs` 里新增：

- `PendingToolApprovalCommandSelector`

同时让 `PendingToolApprovalCommandTarget` 只保留：

- `session_id`
- `selector`

这样 runtime command 输入不再携带整块 `PendingToolApproval`。

### 2. runtime 补 selector-aware bridge

`crates/runtime/src/lib.rs` 里补了三层桥接：

1. `inspect_pending_tool_approval_command_target_matrix(...)`
2. `inspect_pending_tool_approval_command_target_action_availability(...)`
3. `attempt_pending_tool_approval_command_target_action(...)`

然后把 runtime command 映射到新的 selector target，而不是老的 handle-like target。

### 3. 不重做 state machine，只复用现有 resolution path

真正执行 approve / deny 时，没有新造第五套 pending approval 语义，而是直接复用已有路径：

- `approve_pending_tool_call_request_id(...)`
- `deny_pending_tool_call_request_id(...)`
- `approve_pending_tool_call(...)`
- `deny_pending_tool_call(...)`

所以这次是 contract 收口，不是行为重写。

## 关键知识

### 1. “更窄的输入”比“更方便的 payload”更适合 command/transport 边界

如果 command target 直接携带整块 `PendingToolApproval`，调用方就会开始依赖：

- tool arguments
- worker prompt
- trace / step 元数据
- snapshot 时点的局部状态

这些东西对 resolve 动作本身并不是必须的。

把输入收紧成 selector 后，边界更接近“我想操作哪一个 pending request”，而不是“我把当时看到的整块 runtime 状态重新塞回来”。

### 2. `request_id` 是主 admission 键，`call_id` 是兼容 fallback

这次没有改变之前已经落地的策略：

- 如果双方都有 `request_id`，优先比 `request_id`
- 如果没有 `request_id`，才回退到 `call_id`

因此新 command target 仍然兼容 legacy / event-only pending approval。

## 补充知识

### 1. 不是所有“可序列化的数据”都适合进 public contract

工程里一个常见误区是：

- “这个 struct 能 serde，所以可以直接拿去当 command / RPC 输入”

但 transport contract 关注的是：

- 最小必要身份
- 稳定性
- 后续演化成本

能序列化，只说明技术上可传，不说明边界上合适。

### 2. selector 收口后，测试重点要从“字段齐不齐”转向“身份优先级对不对”

所以这次补了一条高价值回归测试：

- 故意给错误的 `call_id`
- 但保留正确的 `request_id`
- 证明 command 仍然按 `request_id` 成功 resolve

这比只检查 struct round-trip 更能说明主线真的前进了。

## 验证

```bash
cargo test -p xagents-core --lib runtime_pending_tool_approval -- --nocapture
cargo test -p xagents-runtime --lib dispatch_command_executes_pending_tool_approval_approve -- --nocapture
cargo test -p xagents-runtime --lib runtime_command_availability_matches_pending_approve_availability -- --nocapture
cargo test -p xagents-runtime --lib dispatch_command_pending_tool_approval_selector_prefers_request_id -- --nocapture
cargo test -p xagents-runtime --lib same_process_control_action_availability_matches_pending_approve_inspection -- --nocapture
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

## 未覆盖项

- 还没有把 CLI approve / deny 改成消费新的 selector contract
- 还没有把 attached reconnect / session action 也统一接成更高层 command transport surface
- 还没有进入 Phase 37 的 remote / transport control plane
- 没有改 `session` 持久化格式
