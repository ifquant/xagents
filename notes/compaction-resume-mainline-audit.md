# Compaction / Resume 行为边界审计

## 目的

这份文档是 `claude-code-best` 主线对齐计划的第 3 包输出。

目标不是再确认 `xagents` 有没有 compaction 文件，而是回答更具体的问题：

- compaction 当前到底只是 persistence / compatibility 能力，还是已经进入 runtime 行为链
- compact 结果是否真正影响 resumed context / planner prompt rebuild
- `SessionMemoryPacket` 当前是行为输入，还是兼容性附带结构
- 下一阶段如果继续实现，应该优先补触发策略、摘要策略，还是行为消费点

本次只看：

- `crates/runtime/src/lib.rs`
- `crates/session/src/lib.rs`
- `crates/core/src/lib.rs`

不扩到 `protocol/schema`。

## 结论先行

当前 compaction 已经超过“仅持久化能力”。

更准确的分类是：

- persistence + compatibility 很强
- resume / planner prompt / active queue restoration 已经进入行为链
- 但 compaction 的触发策略和摘要策略仍然偏简化，主要集中在 session finalize checkpoint

所以它不是纯下游能力，也不是完全成熟的 `claude-code-best` 式行为 compaction。

最准确的判断是：

- compaction 的消费点已经是主线能力
- compaction 的生成/触发策略仍是下一阶段主要缺口

## `core`：协议层已经给 compaction 留出事件与 artifact

`core` 当前已有：

- `ExecutionEvent::CompactionRequested`
- `ExecutionEvent::CompactionCompleted`
- `SessionCompaction`
- `SessionMemoryPacket`
- `CompactionArtifactV2`

这些类型说明 compaction 不只是 `session` 私有文件结构，而是已经进入共享协议层。

其中 `SessionCompaction` 当前携带：

- `active_events_from_seq`
- `turns_compacted`
- `summary`
- `memory_packet`

这让 compact 结果可以同时表达：

- active history window 边界
- 自然语言 summary
- typed memory packet

## `runtime`：compaction 已经有 hook 与 finalize 触发点

### hook 已经是一等 runtime 扩展点

`runtime` 当前定义了：

- `CompactionHook`
- `CompactionPlan`
- `NoopCompactionHook`
- `HistoryWindowCompactionHook`

`AgentRuntime` 默认使用 `NoopCompactionHook`，并通过：

- `with_compaction_hook(...)`

注入具体策略。

这说明 compaction 不是写死在 session store 里的文件操作，而是 runtime 层的可替换行为扩展点。

### `HistoryWindowCompactionHook` 已经会生成 typed memory

`HistoryWindowCompactionHook` 当前不是只返回 summary 字符串。

它会从完整 events 里调用：

- `AgentRuntime::session_memory_packet(events, final_output)`

然后产出：

- `CompactionPlan { active_events_from_seq, summary, memory_packet }`

这说明 compact 结果已经包含 typed behavior memory，而不只是文本摘要。

### finalize 时已经会写 compaction 事件与 compaction 文件

`finalize_session(...)` 当前会：

1. 写 `SessionCompleted`
2. 调 `compaction_hook.compact(...)`
3. 如果有 plan，写 `CompactionRequested`
4. 构造 `SessionCompaction`
5. 写 compaction 文件
6. 写 `CompactionCompleted`
7. snapshot 里记录 `last_compaction_seq`

因此 compaction 已经进入 runtime finalize 行为链。

它不是一个只能离线生成的外部派生文件。

## `session`：compaction 会影响 resume active window 和 resumed context

### `resume(...)` 会读取 latest compaction

`FileSessionStore::resume(...)` 当前会读取：

- events JSONL
- latest snapshot
- latest compaction
- trace summaries

如果存在 latest compaction，它会用：

- `active_events_from_seq`

裁剪 active events。

这说明 compaction 直接影响 resume 后的 active history window。

### `SessionRecord::resumed_context()` 会消费 compaction

`SessionRecord::resumed_context()` 当前从 latest compaction 提取：

- `summary`
- `memory_packet`
- `active_window_start_seq`

再组合：

- `active_events`
- `turns_completed`
- `final_output`

生成 `ResumedContext`。

这说明 compaction 的 summary / memory packet 已经成为 resumed context 的输入。

### planner prompt rebuild 会嵌入 compaction memory

`ResumedContext::planner_prompt_for(...)` 当前会输出：

- completed turns
- active window start seq
- active events count
- summary
- active_queue_memory
- delegation_memory
- memory_packet JSON
- final output
- new request

所以 latest compaction 中的 `memory_packet` 会进入 planner prompt。

这已经是行为消费点，不是单纯持久化。

## runtime 恢复态已经会消费 compact memory

在 `run_session(...)` 的 resumed 分支中，runtime 会把 `ResumedContext` 转成：

- `CoordinatorObservation::ResumedInput`

其中会把 `memory_packet` 拆成：

- `status_answer_count`
- `resume_provenance_history`
- `resume_confirmation_source_history`
- `plan_control_kind_history`
- `dominant_resume_confirmation_pattern`
- `dominant_resume_stop_reason`
- `resumed_append_state`

然后进入 planner routing。

更进一步，runtime 还会在满足条件时使用：

- `planning_artifact_from_memory(...)`

从 `memory_packet.active_queue` 直接恢复 unfinished queue，并产出：

- `QueueUpdateAction::Resume`

这说明 compact memory 已经会改变后续 runtime 行为。

它不是只用于展示，也不是只用于兼容旧状态。

## 当前能力重新分类

### A. 已经进入行为链的部分

以下部分已经是主线能力：

- compaction hook 是 runtime 扩展点
- finalize 时会调用 hook
- compact 结果会落 `SessionCompaction`
- `CompactionRequested` / `CompactionCompleted` 会进入事件流
- resume 会用 `active_events_from_seq` 裁剪 active window
- resumed context 会带回 summary / memory packet
- planner prompt 会嵌入 memory packet
- runtime 会用 memory packet 重建 resume observation
- runtime 可从 memory packet 恢复 unfinished queue

这些都说明 compaction 已经不是纯 persistence。

### B. persistence + compatibility 很强的部分

以下部分已经做得很扎实：

- latest compaction 读取
- legacy compaction 缺 `memory_packet` 时默认兼容
- nested legacy `SessionMemoryPacket` 兼容
- non-state file / symlink / placeholder 保护
- active window 恢复测试
- planner prompt 带 memory packet 的测试

这说明 replay / compatibility 已经不是当前主要风险。

### C. 仍未完全收口的行为边界

当前主要缺口是：

1. compaction 触发点仍集中在 `finalize_session(...)`
   - 这更像 checkpoint compaction
   - 还不是运行中持续压缩策略

2. 默认 runtime 仍是 `NoopCompactionHook`
   - 真实运行是否 compact 取决于外部配置 hook
   - 默认行为并不会主动 compact

3. 摘要策略仍是 `HistoryWindowCompactionHook` 的启发式 summary
   - 它会统计 older window 的 tool completions / merged messages
   - 但还不是模型驱动或语义驱动 summarization

4. `CompactionArtifactV2` 当前在 finalize 里构造但未真正作为公开落盘 artifact 使用
   - 这不是当前主线 blocker
   - 但说明 compaction artifact 边界还没有完全产品化

## 对四个核心问题的回答

### 1. compaction 当前只是 persistence/schema 吗？

不是。

它已经影响：

- active window
- resumed context
- planner prompt
- resumed queue restoration

所以它已经进入行为消费链。

### 2. compact 结果是否真正影响 resumed context / planner prompt rebuild？

是。

`SessionRecord::resumed_context()` 会消费 latest compaction 的：

- summary
- memory_packet
- active_events_from_seq

`planner_prompt_for(...)` 会把这些内容带给 planner。

### 3. `memory_packet` 是行为输入还是兼容性附带数据？

它已经是行为输入。

证据是：

- runtime 从它恢复 resumed observation 的 typed histories
- runtime 从它恢复 active queue
- planner prompt 中直接嵌入 memory packet JSON

因此不能再把 `memory_packet` 当成“只是为了 replay 兼容”。

### 4. 下一阶段应该先补什么？

优先级不是补更多 persistence 兼容，也不是继续扩 schema。

下一阶段更应该补：

1. 运行中 compaction 触发策略
2. 更明确的 compact summary / memory generation policy
3. 只有当新行为需要暴露时，才补配套 protocol / CLI / README

## 这包审计的结论

compaction 比预期更接近主线：

- 消费点已经进入 runtime/resume/planner
- memory packet 已经是行为输入
- active window 已经由 latest compaction 影响

但它还没有完全达到 `claude-code-best` 式主链成熟度，因为：

- 触发策略还偏 finalize checkpoint
- 默认 hook 仍是 noop
- summary 策略仍是启发式

因此下一轮真正的行为实现，不应该再做文档审计，也不应该回到 protocol。

更合理的下一步是：

- 先收紧运行中 compaction 触发策略

也就是让 compaction 不只在 session 结束时发挥作用，而能成为长 session query loop 中更稳定的行为边界。
