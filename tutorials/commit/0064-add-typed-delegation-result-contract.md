## 背景

前一轮已经把 delegation 推进成了 planner 拥有的 step kind：

- `TaskStepKind::Delegation`
- planner 可以直接产出 delegation step
- runtime 会按 step kind 显式进入 delegation contract

但 delegation 的输入输出合同仍然比较松：

- request 侧主要还是 `expected_output: String`
- result 侧主要还是 `produced_output: Option<String>`

这意味着 parent queue 虽然知道“发生了 delegation”，但还不太知道：

- 这个 child 本来承诺返回什么类型的结果
- 现在实际返回的是 knowledge 型结果、action 型结果，还是普通 summary

## 主要目标

这次提交的目标是把 delegation result contract 再结构化一层：

- `DelegationRequest` 增加 typed `result_contract`
- `DelegationResult` 增加 typed `result_payload`
- `DelegationObservation` 也带上这两层信息

这样 parent side 在做 replanning 时，看到的不再只是文本 summary，而是更接近稳定协议的 child result。

## 改动概览

### 1. `core` 新增 delegation result contract 类型

在 `crates/core/src/lib.rs` 中新增了：

- `DelegationResultKind`
- `DelegationResultContract`
- `DelegationResultPayload`

当前内置 kind 有：

- `SummaryText`
- `KnowledgeResult`
- `ActionResult`
- `CriticReview`

然后把它们接进了这些类型：

- `DelegationRequest.result_contract`
- `DelegationResult.result_payload`
- `DelegationObservation.result_contract`
- `DelegationObservation.result_payload`
- `DelegationMemoryEntry.result_contract`

这样 request、result、memory、observation 四个层面开始共用同一套 delegation 合同。

### 2. runtime 会按 step kind 推断 result contract

在 `crates/runtime/src/lib.rs` 中新增了：

- `delegation_result_contract_for_step()`

它目前的规则很直接：

- `Knowledge` step -> `KnowledgeResult`
- `Action` step -> `ActionResult`
- `Delegation` step -> 再根据内部 instruction 推断底层 path
- `CriticReview` -> `CriticReview`
- 其他情况 -> `SummaryText`

也就是说，现在 delegation 不只是“要不要委托”，还包括“委托回来以后，parent 应该期待什么结果类型”。

### 3. child result 现在会带 typed payload 回流

`worker_delegation_result()` 这次改成了：

- 继续保留 `summary`
- 继续保留 `produced_output`
- 额外补上 `result_payload`

这样 planner / trace / memory 看到的不再只是自由文本，而是：

- kind
- content

这对后续做更细的 parent queue merge 很重要。

### 4. memory 和 trace 现在也会保留这层 contract

在 compaction / memory 重建里：

- `DelegationRequested` 会把 `result_contract` 写进 `DelegationMemoryEntry`

在 trace 展示里：

- `DelegationRequested` 会显示 contract kind
- `DelegationCompleted` 会显示 payload 预览
- `DelegationObservation` 也会显示 contract kind

所以这次不只是 runtime 内部状态更强了，审计面也同步可见。

## 关键知识

### 1. `summary` 和 `result contract` 解决的是不同问题

很多系统喜欢只留一句 summary，但 summary 主要适合：

- 人快速读
- trace 里做概览

而 result contract 更适合：

- planner 做程序化判断
- parent queue 决定后续 merge 策略
- 后续 remote protocol 保持稳定

两者都要保留，但用途不同。

### 2. 先做 typed contract，比先做复杂 child lifecycle 更划算

如果 child session 生命周期还没完全独立，最划算的强化点通常不是“先把子会话做得更重”，而是：

- 先把 parent/child 之间交换的数据合同做强

因为这样：

- runtime 逻辑更稳
- planner 输入更清楚
- trace / replay 更容易读

这次就是沿着这个顺序推进的。

## 补充知识

### 1. 事件流调试时，先看 `DelegationRequested` 再看 `DelegationCompleted`

如果 delegation 行为对不上，最快的排查顺序通常是：

1. `DelegationRequested`
   - contract 是否正确
2. `DelegationCompleted`
   - payload kind/content 是否正确
3. `DelegationObservation`
   - 是否完整回流给 planner

这样比只看最终输出更容易定位问题在哪一层丢失。

### 2. 把类型收进 memory，才能让 resume 真正“记住协议”

如果一个 contract 只存在于运行中，resume 之后其实还是丢的。

这次把 `result_contract` 同时写进 `DelegationMemoryEntry`，就是为了让：

- compaction 后
- resumed planner prompt 里
- 后续 queue continuation

都还能保留“当时 child 应该返回什么类型”的事实。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib delegation
cargo test
```

关键验证点包括：

- `delegation_observation_round_trips`
- `delegatable_model_step_emits_worker_delegation_events`
- `model_backed_planner_can_emit_explicit_delegation_step`
- `delegation_completion_can_trigger_replanning`

## 未覆盖项

这次还没有覆盖：

- planner 根据 `result_contract.kind` 做更细粒度 queue merge 策略
- action delegation 的结构化 JSON payload 深校验
- child session 的独立生命周期
- delegation contract 的跨 session 查询过滤接口
