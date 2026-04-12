## 背景

上一轮已经让 resumed session 在 continuation 请求下可以直接恢复 unfinished queue。

但还有一个明显缺口：恢复后的 queue 虽然在继续同一条工作链，事件上却还是默认新建 `PlanningTraceId`。这会让 trace 回放出现一种割裂感：

- 人看起来是在接着做同一件事
- 但系统审计上却像是另外开了一条新 trace

## 主要目标

这次提交要把 direct resume queue 再对齐一步：

- 在 `SessionMemoryPacket` 里保存最近 queue 的 `trace_id`
- direct resume queue 时优先复用这个 trace id
- 让 resumed planner prompt 也能显式看到这条 trace

## 改动概览

### 1. `SessionMemoryPacket` 新增 `active_queue_trace_id`

在 `crates/core/src/lib.rs` 中，`SessionMemoryPacket` 新增了：

- `active_queue_trace_id: Option<PlanningTraceId>`

同样带了 `serde(default)`，保证旧 compaction 文件还能正常反序列化。

### 2. compaction 会把 queue trace id 一起回放进 memory

在 `crates/runtime/src/lib.rs` 中，`session_memory_packet()` 现在在扫描 `TaskQueueRecorded` 时，会同时记录：

- queue snapshot
- queue update action
- queue trace id

这样 resume memory 不只知道“还有哪些 queue steps”，还知道“它们本来属于哪条 planning trace”。

### 3. direct resume queue 优先复用这条 trace

`planning_artifact_from_memory()` 现在不再只返回 `PlanningArtifact`，还会连同 memory 里的 trace id 一起返回。

在 `ResumedInput` 分支上：

- 如果命中 direct queue resume
- 且 memory 里有 `active_queue_trace_id`

runtime 就直接沿用这条 trace，而不是新建一个 `PlanningTraceId`。

### 4. resumed planner prompt 也能看到 queue trace

`crates/session/src/lib.rs` 里的 `planner_prompt_for()` 现在会把 queue memory 摘要写成：

```text
active_queue_memory: trace_id=...; action=...; goal=...; steps=...
```

这样人类和模型在恢复阶段都更容易判断：当前是在延续哪条工作链。

## 关键知识

### 1. “同一条工作链” 和 “同一条 trace” 最好尽量对齐

如果 runtime 行为上是在接着做同一件事，但 trace 上总是被切断，后续问题会很多：

- 回放不连贯
- 审计时难以比较“恢复前后”是否还是同一路径
- planner 质量分析很容易误把恢复当成全新规划

所以 direct resume queue 这种语义，本来就更适合沿用原 trace。

### 2. trace 复用不等于所有 resume 都要复用 trace

这次只在一个很明确的条件下复用：

- resumed request 是 continuation intent
- memory 里确实有 unfinished queue
- 这条 queue 有可复用的 trace id

如果是一个新请求，还是应该走新的 planning decision / 新的 trace，避免把不同任务混在一起。

## 补充知识

### 1. 向后兼容的持久化扩展，首选可空字段

这次又一次验证了一个很稳的做法：

- 新增持久化字段时，优先 `Option<T>`
- 同时加 `serde(default)`

这能让系统在演进时不必一次性迁移所有旧数据。

### 2. trace id 最好尽量贯穿“memory -> runtime -> replay”

如果 trace id 只存在于事件流里，而 memory 和 runtime 恢复逻辑看不到它，那 resume 之后仍然容易断链。

这次把 trace id 从事件流推进到了：

- memory packet
- resumed prompt
- direct resume runtime path

这三层连起来，恢复链路才更一致。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-runtime --lib
cargo test
```

关键测试包括：

- `continue_session_can_resume_unfinished_queue_directly`
  验证 direct resume queue 会沿用原 trace
- `resume_context_carries_queue_aware_memory_packet`
  验证 resumed memory packet 和 planner prompt 里都带 queue trace 信息

## 未覆盖项

这次还没有覆盖：

- planner fallback 路径是否也应该复用某些 trace
- delegation child queue 的 trace 恢复
- trace 合并/拆分策略的更正式规则
- CLI trace 视图上对“restored from prior trace”的专门标记
