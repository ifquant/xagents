# 0480: 在 runtime 内部收口 approve / deny resolution workflow

这次提交继续推进 `Phase 34`，但依然严格保持在 runtime-only 范围。

前面两刀已经完成了两件事：

- 用 `ControlRequestRecord` 统一表达 active / resolved pending approval
- 让 runtime/session 的 `inspect_control_request(...)` 能稳定投影这些 summary

但 resolver path 自身仍然很散：

- `approve_pending_tool_call(...)`
- `approve_pending_tool_call_request_id(...)`
- `deny_pending_tool_call(...)`
- `deny_pending_tool_call_request_id(...)`

虽然外部看起来只是四个 API，内部其实都在重复做同一类工作：

- 读取 pending boundary
- 按 `call_id` 或 `request_id` 匹配当前 request
- 做 legacy fallback / legacy rejection
- 拿 snapshot/task bookkeeping
- 再按批准/拒绝两个分支继续执行

## 这次为什么不改 public API

如果这里直接改 public surface，很容易把这刀一下拉大：

- CLI 要不要同步改
- `call_id` / `request_id` 兼容策略要不要公开成新 contract
- `cancel / interrupt` 是否也要一起并入

这些都不适合在这一刀里解决。

所以这次只做一件更稳的事：

- 外部 API 完全保持不变
- 只把 runtime 内部的 approve / deny resolution workflow 先统一起来

## 这次具体做了什么

### 1. 显式拆出 selector / action

在 `crates/runtime/src/lib.rs` 里新增了很小的内部枚举：

- `PendingToolApprovalResolutionSelector`
  - `CallId(ToolCallId)`
  - `RequestId(PendingToolApprovalId)`
- `PendingToolApprovalResolutionAction`
  - `Approve`
  - `Deny { reason }`

这不是新的 public contract，而是为了把 runtime 内部原本隐式散落的两个维度说清楚：

- 现在是按哪种 key 在找 request
- 现在要执行哪种 resolution 分支

### 2. 统一准备阶段

这次真正的核心收口点是：

- `prepare_pending_tool_approval_resolution(...)`

它统一负责：

- resume 当前 session
- 提取 pending approval
- 校验 `call_id` / `request_id`
- 处理 legacy pending approval 没有 `request_id` 的 rejection/fallback
- 拿到 snapshot、task_id、events 和 turn bookkeeping

这样 approve / deny 两条线就不再各自写一份同样的前置逻辑。

### 3. 统一 finalize bookkeeping

除了准备阶段，这次还顺手把共同的 finalize 逻辑收成了：

- `finish_pending_tool_approval_resolution(...)`

它统一处理：

- `TurnCompleted`
- `finalize_session(...)`
- `SessionHandle` 返回值拼装

所以 approve / deny 两边现在不仅共享 request preparation，也共享 resolution 收尾。

### 4. 分支行为仍然保持原有语义

这次没有强行把 approve / deny 后半段揉成不可读的大函数。

保留下来的差异仍然很明确：

- `Approve`
  - 写 `ToolCallApproved`
  - 继续执行 tool
  - merge output / complete / fail / timeout
- `Deny`
  - 写 `ToolCallDenied`
  - 走现有 permission denied observation / replanning path
  - 以 denied outcome finalize

也就是说，这一刀统一的是 workflow skeleton，不是抹平两种行为的真实差异。

### 5. 顺手补齐 deny 的 legacy request-id coverage

approve 之前已经有一条 legacy request-id fallback coverage；deny 这边缺同等级测试。

这次补了 targeted runtime test，确认：

- legacy pending approval 没有 `request_id` 时
- request-id deny 会显式拒绝
- 但旧的 call-id deny 路径仍然能工作

这能锁住“统一 helper 之后，deny 不会悄悄丢掉 legacy 兼容”。

## 这次没有做什么

这次仍然没有做：

- `cancel / interrupt` 的统一 resolution helper
- 新的 public resolver API
- CLI 改动
- core/session/protocol 结构改动
- websocket / bridge / remote transport

所以这一步不是 Phase 34 的完成，只是把 approve / deny 先纳入同一条 internal helper family。

## 为什么这一步重要

到这一步为止，Phase 34 已经不只是“能投影 request”，而是开始真正收口 resolver path：

- shared pending boundary extraction
- shared selector validation
- shared legacy fallback / rejection semantics
- shared finalize bookkeeping

这意味着后面如果继续把 `cancel / interrupt` 往统一 control-request lifecycle 上收，不需要再从四套散开的 approve / deny 路径重新拆一次。

## 验证

这次按 runtime-only 窄切片验证：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

## 下一步

这一步之后最自然的下一刀已经很明确：

- 不是再补 `ToolApproval` projection
- 也不是马上重做 public API

而是继续看 `cancel / interrupt` 能不能进入同一套 internal control-request resolution helper family，同时保持现有 same-process surface 不变。
