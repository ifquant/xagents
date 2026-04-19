## 背景

上一轮我们已经把 `resume_confirmation_source` 加进了 `session` 的 summary/query/aggregate。

那一轮解决的是“看得见”的问题：

- trace summary 里能直接知道是 `LowBudget` 还是 `HistoryBased`
- query / aggregate 不必再从 `ResumeProvenance` 名字里硬猜

但 runtime 和 planner 里还有一个更深的问题没有解决：

- 恢复策略本身仍然主要靠 `ResumeProvenance` 名字来判断确认来源

这意味着：

- session/query 层已经有了显式 `ResumeConfirmationSource`
- runtime/brains 却还在解析更底层的 provenance

这会让协议分层不干净，也让后续继续演化恢复策略时更容易出现“分析层和执行层各自维护一套逻辑”的问题。

## 主要目标

这次提交的目标是把 `resume confirmation source` 从 session 层的派生概念，推进成 core/runtime/brains 共用的正式协议。

具体来说，就是做三件事：

1. 在 `core` 定义稳定的 `ResumeConfirmationSource` 与 history 类型
2. 让 `SessionMemoryPacket`、`PlannerObservation::ResumedInput`、`PlannerContextPacket` 都显式携带这组 source history
3. 让 runtime / planner policy 改成优先消费这组强类型 source，而不是继续从 provenance 名字里反推

## 改动概览

### 1. `crates/core/src/lib.rs`

新增了两类核心类型：

- `ResumeConfirmationSource`
  - `LowBudget`
  - `HistoryBased`
- `ResumeConfirmationSourceHistoryEntry`

并把它们接进了这些稳定协议：

- `SessionMemoryPacket`
  - `active_queue_resume_confirmation_source`
  - `resume_confirmation_source_history`
- `PlannerObservation::ResumedInput`
  - `resume_confirmation_source_history`
- `PlannerContextPacket`
  - `resume_confirmation_source_history`

这一步的意义是：确认来源不再只是 session crate 内部的派生标签，而是变成了整个 resumed control-path 共用的正式输入。

### 2. `crates/runtime/src/lib.rs`

runtime 这次主要做了两类收口：

#### a. memory 重建

`session_memory_packet(...)` 现在除了累计 `resume_provenance_history`，还会：

- 从 `TaskQueueRecorded { resume_provenance }` 推导 `active_queue_resume_confirmation_source`
- 累计 `resume_confirmation_source_history`

这样恢复出来的 memory packet 自身就是完整的，不需要 planner/runtime 再反查事件流。

#### b. resumed continuation policy

原来像：

- 弱确认词是否允许 direct resume
- low-budget / history-based 谁优先

这些判断都主要是从 `ResumeProvenanceHistoryEntry` 里找：

- `LowBudgetStatusFollowUpConfirmation`
- `HistoryBasedStatusFollowUpConfirmation`

现在改成优先读：

- `ResumeConfirmationSource::LowBudget`
- `ResumeConfirmationSource::HistoryBased`

也就是说，runtime 真正消费的已经是“确认来源分类”，不是 provenance 名字本身。

### 3. `crates/brains/src/lib.rs`

built-in planner 的 `model-backed` router 也做了同样的升级。

它现在会先从：

- `PlannerObservation::ResumedInput.resume_confirmation_source_history`
- 或 `PlannerContextPacket.resume_confirmation_source_history`

读取 source history，再决定：

- 是否把 `ok` 识别成 resumed confirmation follow-up
- low-budget fallback 时是否前置 history-based confirmation 的 follow-up

这一步很关键，因为它让 planner 和 runtime 终于吃的是同一层语义，而不是“一个看 source，一个看 provenance”。

### 4. `crates/session/src/lib.rs`

session 这次主要是配合协议上移：

- 直接复用 `xagents_core::ResumeConfirmationSource`
- 不再自己维护一份平行 enum
- resumed planner prompt / trace observation summary 也会把新的 source history 带出来

这让 `session` 从“局部定义者”变成了“协议消费者”，层次更合理。

## 关键知识

### 为什么 `ResumeProvenance` 和 `ResumeConfirmationSource` 不能混为一谈

可以把它们理解成两个层次：

#### `ResumeProvenance`

它回答的是：

- 这次 resume 具体是通过哪条运行时路径触发的？

例如：

- `ExplicitContinue`
- `LowBudgetPreplannedWrapUp`
- `LowBudgetStatusFollowUpConfirmation`
- `HistoryBasedStatusFollowUpConfirmation`

这更接近 execution-level reason。

#### `ResumeConfirmationSource`

它回答的是：

- 如果这是一次“状态答复后的确认继续”，它属于哪一类确认来源？

例如：

- `LowBudget`
- `HistoryBased`

这更接近 policy-level classification。

两者都重要，但它们服务的问题不同。

如果把 policy 直接绑死在 provenance 名字上，就会让执行细节反向污染控制面设计。

## 补充知识

### 补充 1：什么叫“把派生维度上提成协议”

一个维度最初常常是局部派生出来的，比如：

- session summary 为了更容易检索，临时从 provenance 推导一个 source

如果后面发现：

- runtime 要用它
- planner 要用它
- trace/query 要用它
- memory 恢复也要带它

那就说明它已经不再是局部显示逻辑，而是跨层协议。

这时候最稳的做法不是“每层都自己再推导一次”，而是把它正式提升成 core 类型。

### 补充 2：为什么这次还保留 `ResumeProvenanceHistory`

因为 provenance 仍然有价值。

例如：

- query 仍然需要按 `ExplicitContinue` / `LowBudgetPreplannedWrapUp` / `HistoryBasedStatusFollowUpConfirmation` 做细分
- replay 也需要知道具体 runtime 走的是哪条触发路径

所以这次不是用 source 替换 provenance，而是把：

- provenance history
- confirmation source history

都保留下来，各自服务不同层次的判断。

## 验证

这次实际跑过：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-session --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
```

最后又跑了：

```bash
cargo fmt
cargo test
```

重点覆盖：

- core packet / observation round-trip
- session resumed observation / summary 回放
- planner 对 resumed confirmation source history 的消费
- runtime 对 weak confirmation / history-based continuation 的 direct resume policy

## 未覆盖项

这次故意没做：

- 不新增新的 `ResumeConfirmationSource` 分类
- 不删除 `ResumeProvenance`
- 不改变 trace-search 的已有过滤语义
- 不扩展更多基于 source history 的 aggregate policy

所以这次提交的定位是：

把 resumed confirmation source 从“session 层可见的分析字段”，推进成“core/runtime/brains 共用的控制面协议”。
