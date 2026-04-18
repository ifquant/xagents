## 背景

前两轮已经把 delegation 推进到了两个层面：

- 事件流里有 `DelegationRequested` / `DelegationCompleted`
- `SessionMemoryPacket` 里有 `delegation_history`

但 planner 还看不到 delegation result 本身。这会导致一个不对称状态：

- runtime 知道某个 step 是通过 delegation 完成的
- resume 也能回忆这件事
- 但 delegation 刚完成的那个瞬间，planner 不能立刻拿这个结果继续规划

这和前面已经打通的 `tool failure`、`timeout`、`critic review` 控制链不一致。

## 主要目标

这次提交的目标是把 delegation 结果接进 planner 主链：

- 定义 typed `DelegationObservation`
- 让 built-in planner 理解它
- 让 runtime 在 delegation 完成后立刻触发 replanning
- 保持 queue continuation 和 failure/review 控制路径兼容

## 改动概览

### 1. `core` 新增 `DelegationObservation`

在 `crates/core/src/lib.rs` 中：

- 新增 `DelegationObservation`
- `PlannerObservation` 新增 `DelegationCompleted(...)`

这个 observation 目前包含：

- `originating_request`
- `task_step_id`
- `goal`
- `expected_output`
- `status`
- `summary`
- `produced_output`

这样 delegation result 不再只是 event log 里的原始结果，而是进入了统一的 planner 输入协议。

### 2. `brains` 现在能把 delegation 当成 control observation

在 `crates/brains/src/lib.rs` 中：

- placeholder `model-backed` planner 会识别 `DelegationObservation`
- `replan_original_request()` 也会从 delegation packet 里还原原始 request

这意味着 built-in planner 现在对下面这些控制输入是对称的：

- `ToolFailureObservation`
- `ReviewObservation`
- `DelegationObservation`
- `PermissionDeniedObservation`
- `TimeoutObservation`

### 3. runtime 在 delegation 完成后会立刻回流给 coordinator

在 `crates/runtime/src/lib.rs` 中：

- 新增 `CoordinatorObservation::DelegationCompleted`
- worker 在 delegation success / failure / timeout 后，不只写 `ExecutionEvent::DelegationCompleted`
- 还会把结果包装成 `DelegationObservation` 再交给 `plan_next_turn()`

行为上有两个关键点：

1. delegation success:
   如果 planner 给出 follow-up，就优先按 planner 继续；
   如果 planner 不给动作，再回退到原来的 queue continuation。

2. delegation failure:
   先尝试 delegation-aware replanning；
   如果 planner 不给恢复动作，再回到已有的 failure / critic 路径。

这样 delegation 被真正接进了 `observe -> plan -> execute` 闭环，而不是只作为旁路审计事实。

### 4. `session` trace 现在能读懂这类 observation

在 `crates/session/src/lib.rs` 中：

- `describe_planner_observation()` 新增了 `DelegationCompleted`

所以 trace/detail/replay 现在不会把这类 observation 视为未知分支。

## 关键知识

### 1. “有 delegation 事件”不等于“planner 真能消费 delegation 结果”

这是 agent runtime 里很常见的一个误区：

- 可审计事件解决的是“事后可追溯”
- planner observation 解决的是“当下可决策”

如果只有前者，没有后者，系统会看起来“记录得很完整”，但控制流还是断的。

### 2. delegation-aware replanning 不能破坏原有 queue continuation

delegation 这次不是被实现成“任何完成都必须重规划”。

更稳的策略是：

- 先给 planner 一个显式机会
- planner 不接手时，再继续原 queue

这样既让 delegation result 进入主链，又不会让现有线性 queue 无缘无故抖动。

## 补充知识

### 1. typed observation 最重要的价值，是把控制路径对齐

如果某些分支用 typed protocol，另一些分支还靠自由文本，runtime 会越来越难维护。

这次把 delegation 也收进 `PlannerObservation`，就是为了让：

- tool
- review
- timeout
- critic
- delegation

都走同一种 coordinator/planner 协议。

### 2. 旧测试有时需要改“语义断言”，而不是只改字符串

这次有一个旧测试原来断言 knowledge follow-up 里会看到 `ExternalResult`。

现在 knowledge step 因为可 delegation，follow-up 输入变成了 `DelegationCompleted`。这里不是行为退化，而是协议升级，所以正确修法是把断言对齐到新语义。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-core --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib delegation
cargo test
```

关键新增验证包括：

- `delegation_observation_round_trips`
- `planner_route_understands_structured_delegation_observation`
- `delegation_completion_can_trigger_replanning`

## 未覆盖项

这次还没有覆盖：

- planner 显式产出独立的 `Delegation` step kind
- delegation result 对 queue 的 `Append/Replace/Stop` 策略细化
- child session 的独立生命周期
- delegation-aware compaction summary 定制
