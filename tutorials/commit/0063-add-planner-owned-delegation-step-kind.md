## 背景

上一轮已经把 delegation result 接进了 planner 控制链：

- runtime 会记录 `DelegationRequested` / `DelegationCompleted`
- delegation 完成后会生成 `DelegationObservation`
- coordinator / planner 可以基于这个 observation 再决定下一步

但 delegation 触发本身还主要依赖这一套旧逻辑：

- 某个 step 的 `delegatable = true`
- runtime 在执行时自己判断“要不要委托”

这意味着 planner 还不能显式表达：

- “这一步本来就是 delegation step”

这会让 planner 和 runtime 的职责边界还是有一点模糊。

## 主要目标

这次提交的目标是把 delegation 再往前推进一层：

- 新增正式的 `TaskStepKind::Delegation`
- 让 built-in planner 可以直接产出这种 step
- 让 runtime 按 step kind 显式走 delegation contract

这样 delegation 就不再只是 runtime 的执行时推断，而变成 planner artifact 的一部分。

## 改动概览

### 1. `core` 新增 `TaskStepKind::Delegation`

在 `crates/core/src/lib.rs` 中：

- `TaskStepKind` 增加了 `Delegation`

语义上它表示：

- 这一步不是普通 `Model` / `Knowledge` / `Action` step
- 而是 planner 已经明确决定“这一步要作为 delegation 来执行”

这一步很重要，因为它把“委托”从布尔属性推进成了显式 step 类型。

### 2. runtime 现在把 delegation kind 当成 first-class 执行语义

在 `crates/runtime/src/lib.rs` 中：

- `should_delegate_step()` 不再只看 `delegatable`
- 现在如果 step kind 是 `Delegation`，也会直接进入 delegation contract

同时补了一个 `planning_path_for_step()`：

- `Tool` -> `Tool`
- `Model` -> `Model`
- `Knowledge` -> `Knowledge`
- `Action` -> `Action`
- `Delegation` -> 根据内部 instruction 推断真实执行路径

这让 delegation step 即使内部包装的是 `knowledge:...`，planner decision 和 queue 恢复时也还能保留正确的“底层执行路径”。

### 3. built-in `model-backed` planner 可以直接产出 delegation step

在 `crates/brains/src/lib.rs` 中：

- 对 `delegate ...` 这类请求，placeholder planner 不再只输出普通 `Model` step
- 它现在会构造一个真正的 `PlanningArtifact`
- queue 第一个 step 会是 `TaskStepKind::Delegation`

当前内置的简单规则是：

- `delegate look up ...` / `delegate research ...` / `delegate recall ...`
  会优先包装成 `knowledge:...`
- `delegate run action ...`
  会优先包装成 `action:...:{}`
- 其他情况就保持普通文本 instruction，但 step kind 仍然是 `Delegation`

也就是说，planner 现在已经开始显式拥有“是否委托”这个决定权。

### 4. 新增两层验证

这次新增了两类测试：

1. `brains` 层：
   - `planner_route_can_emit_explicit_delegation_step`
   - 验证 placeholder planner 真的会产出 `TaskStepKind::Delegation`

2. `runtime` 层：
   - `model_backed_planner_can_emit_explicit_delegation_step`
   - 验证真正跑起来时，planner 产出的 delegation step 会进入 runtime 的 delegation contract，并产生 `DelegationRequested`

## 关键知识

### 1. `delegatable: bool` 和 `TaskStepKind::Delegation` 不是一回事

它们的职责不同：

- `delegatable: bool`
  表示 runtime 允许把这一步委托出去
- `TaskStepKind::Delegation`
  表示 planner 已经明确决定这一步就是 delegation

前者更像“执行权限”，后者更像“计划语义”。

把这两个概念分开，runtime 的职责边界会清楚很多。

### 2. delegation step 仍然可以有底层执行路径

这次没有把 delegation 变成“完全不关心里面做什么”的黑盒。

相反，`Delegation` step 还是会带一个内部 instruction，例如：

- `knowledge:workspace layout`
- `action:foo:{}`
- `summarize delegated work`

这样：

- 上层语义是 delegation
- 底层执行面仍然可以映射回 model / knowledge / action

这对 trace、resume、planner decision 都更稳定。

## 补充知识

### 1. 测试基座一定要对到真实 planner

这次调试里有一个很典型的小坑：

- `runtime_for()` 默认挂的是 `HeuristicPlannerRouter`
- 但我们想验证的是 `ModelBackedPlannerRouter`

如果测试基座没切到真实 planner，最后看到的失败很像“实现没生效”，其实只是测试根本没打到目标路径。

### 2. 看 event log 比猜 trace summary 更可靠

当断言对不上时，这次最快的定位方式不是继续猜，而是直接看：

- `events/<session-id>.jsonl`

因为 `PlannerDecisionRecorded` 和 `TaskQueueRecorded` 已经把 planning artifact 原样落下来了，原始事件通常比高层 summary 更适合做协议级调试。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-brains --lib planner_route_can_emit_explicit_delegation_step
cargo test -p xagents-runtime --lib delegation
cargo test
```

关键新增验证包括：

- `planner_route_can_emit_explicit_delegation_step`
- `model_backed_planner_can_emit_explicit_delegation_step`

## 未覆盖项

这次还没有覆盖：

- planner 显式产出独立 `Delegation` path（目前还是 step kind + 底层 path 组合）
- delegation step 的专门 queue update policy
- child worker 的独立 session 生命周期
- delegation step 的跨 session 专项查询与统计
